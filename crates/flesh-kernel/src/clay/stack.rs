//! Clay that is the sum of others.
//!
//! What is sculpted while a slider of the creature is made, or on a layer, has clay to itself:
//! a [sheet](Clay::sheet). The creature wears the clay that is always there plus so much of
//! each sheet as its slider says, or none of it while a layer is hidden. No stroke is done
//! again for that, however a slider moves: only the pages that a sheet has clay on are added
//! up anew, and only those go to the graphics card.

use std::collections::{BTreeSet, HashMap, HashSet};

use rayon::prelude::*;

use super::{Arc, CHILDREN, Cell, Clay, EMPTY, MADE, Ordering, PAGE, Page, Patch};

/// A brick and the grid that it is on.
type Key = ([i32; 3], u8);

/// What was last seen of some clay that is in the sum.
struct Seen {
    /// The slider that it is the sheet of, or `None` for what is always there.
    name: Option<Arc<str>>,
    made: u64,
    state: [u64; 6],
    weight: f32,
    pages: HashMap<Key, Arc<Page>>,
}

/// Clay and the [sheets](Clay::sheet) on top of it, added up.
pub struct Stack {
    mix: Arc<Clay>,
    /// The clay that is always there comes first.
    seen: Vec<Seen>,
    /// What was brought back up to a bone, because all of them together dug into it.
    lifted: HashSet<Key>,
}

/// Something that is different whenever the clay is.
fn state(clay: &Clay) -> [u64; 6] {
    let counts = [&clay.cells.len(), &clay.pages.len(), &clay.free.len()];
    let [cells, pages, free] = counts.map(|count| *count as u64);
    [
        clay.clock,
        clay.laid,
        cells,
        pages,
        free,
        clay.tables.len() as u64,
    ]
}

fn pages(clay: &Clay) -> HashMap<Key, Arc<Page>> {
    let mut pages = HashMap::new();
    clay.each_page(|at, grid, page| {
        pages.insert((at, grid as u8), clay.pages[page as usize - 1].clone());
    });
    pages
}

impl Stack {
    /// With nothing on top of this clay yet.
    pub fn new(plain: &Clay) -> Self {
        let mut mix = plain.clone();
        // Nothing is sculpted on it.
        mix.strokes.clear();
        mix.patch = Patch::default();
        mix.others.clear();
        mix.spared.clear();
        (mix.shown, mix.folds) = (None, None);
        mix.owed.clear();
        // Whoever has a copy of the other clay must not take this for the same.
        let made = MADE.fetch_add(1 << 32, Ordering::Relaxed);
        (mix.clock, mix.made) = (made, made);
        mix.stamps.fill(made);
        mix.laid = made;
        let seen = Seen {
            name: None,
            made: plain.made,
            state: state(plain),
            weight: 1.0,
            pages: pages(plain),
        };
        Self {
            mix: Arc::new(mix),
            seen: vec![seen],
            lifted: HashSet::new(),
        }
    }

    /// The sum of `plain` and so much of each sheet. That is fastest if nobody holds the last
    /// one anymore. Sheets that are not as fine as `plain`, or somewhere else, are left out.
    pub fn wear(&mut self, plain: &Clay, sheets: &[(&Clay, f32)]) -> Arc<Clay> {
        let is_even = |clay: &Clay| clay.voxel == plain.voxel && clay.low == plain.low;
        if self.seen[0].made != plain.made || !is_even(&self.mix) {
            *self = Self::new(plain);
        }
        let sheets = sheets.iter().filter(|(sheet, _)| is_even(sheet));
        let sheets =
            sheets.filter_map(|(sheet, weight)| Some((sheet.sheet.clone()?, *sheet, *weight)));
        let sheets: Vec<_> = sheets.collect();
        let mut dirty: HashSet<Key> = HashSet::new();
        self.seen.retain(|seen| {
            let is_there = |(name, sheet, _): &(Arc<str>, &Clay, f32)| {
                Some(name) == seen.name.as_ref() && sheet.made == seen.made
            };
            let stays = seen.name.is_none() || sheets.iter().any(is_there);
            if !stays {
                dirty.extend(seen.pages.keys());
            }
            stays
        });
        let plain = [(None, plain, 1.0)];
        let sheets = sheets
            .into_iter()
            .map(|(name, sheet, weight)| (Some(name), sheet, weight));
        let all: Vec<_> = plain.into_iter().chain(sheets).collect();
        let is_changed = |(name, clay, weight): &(Option<Arc<str>>, &Clay, f32)| {
            let seen = self.seen.iter().find(|seen| seen.name == *name);
            seen.is_none_or(|seen| seen.state != state(clay) || seen.weight != *weight)
        };
        if dirty.is_empty() && !all.iter().any(is_changed) {
            return self.mix.clone();
        }
        let mix = Arc::make_mut(&mut self.mix);
        mix.clock += 1;
        let worn = all.iter().filter(|(_, _, weight)| *weight > 0.0);
        mix.cuts = worn.flat_map(|(_, clay, _)| clay.cuts()).collect();
        let terms = all.iter().filter(|(_, _, weight)| *weight != 0.0);
        let terms: Vec<_> = terms.map(|(_, clay, weight)| (*clay, *weight)).collect();
        let stops = |clay: &&Clay| clay.strokes.iter().any(|(deed, _)| deed.stops());
        let stopping = terms.iter().map(|(clay, _)| *clay).find(stops);
        let floor = stopping.and_then(|clay| clay.floor.clone());
        for (name, clay, weight) in all {
            let known = self.seen.iter().position(|seen| seen.name == name);
            let known = known.unwrap_or_else(|| {
                self.seen.push(Seen {
                    name: name.clone(),
                    made: clay.made,
                    state: [0; 6],
                    weight,
                    pages: HashMap::new(),
                });
                self.seen.len() - 1
            });
            let seen = &mut self.seen[known];
            if seen.state != state(clay) {
                mix.take_in(clay, name.is_none());
                let now = pages(clay);
                let is_new = |(key, page): &(&Key, &Arc<Page>)| {
                    let old = seen.pages.get(*key);
                    old.is_none_or(|old| !Arc::ptr_eq(old, page))
                };
                dirty.extend(now.iter().filter(is_new).map(|(key, _)| *key));
                let gone = seen.pages.keys().filter(|key| !now.contains_key(*key));
                dirty.extend(gone);
                (seen.pages, seen.state) = (now, state(clay));
            }
            if seen.weight != weight {
                dirty.extend(seen.pages.keys());
                seen.weight = weight;
            }
        }
        // Each of them ends at the bones by itself, and so has the sum of them to.
        let mut worn = self.seen.iter().filter(|seen| seen.weight != 0.0);
        let floor = floor.filter(|_| worn.nth(1).is_some());
        if !mix.stands_on(floor.as_deref()) {
            dirty.extend(self.seen.iter().flat_map(|seen| seen.pages.keys()));
            mix.stand_on(floor);
        }
        let cell = |(at, grid): &Key| Clay::cell_of(*at, usize::from(*grid));
        let cells: HashSet<_> = match self.lifted.is_empty() && mix.floor.is_none() {
            true => HashSet::new(),
            false => dirty.iter().map(cell).collect(),
        };
        self.lifted.retain(|key| {
            let is_again = cells.contains(&cell(key));
            if is_again {
                dirty.insert(*key);
            }
            !is_again
        });
        let seen = &self.seen;
        let mixed = dirty.par_iter().map(|key| {
            let shown = seen.iter().filter(|seen| seen.weight != 0.0);
            let terms = shown.filter_map(|seen| Some((seen.pages.get(key)?, seen.weight)));
            let terms: Vec<_> = terms.collect();
            let values = match terms[..] {
                [] => None,
                [(page, 1.0)] => Some(page.clone()),
                _ => {
                    let mut sum = EMPTY;
                    for (page, weight) in terms {
                        for (sum, value) in sum.iter_mut().zip(page.iter()) {
                            *sum += weight * value;
                        }
                    }
                    Some(Arc::new(sum))
                }
            };
            (*key, values)
        });
        let mixed: Vec<_> = mixed.collect();
        for ((at, grid), values) in mixed {
            let grid = usize::from(grid);
            let page = mix.page_at(at, grid);
            let Some(values) = values else {
                // Nobody has clay here anymore.
                let is_flat = |page: u32| {
                    let i = page as usize - 1;
                    mix.highs[i] == 0.0 && mix.lows[i] == 0.0
                };
                if let Some(page) = page.filter(|page| !is_flat(*page)) {
                    mix.write(page, Arc::new(EMPTY));
                }
                continue;
            };
            let page = page.or_else(|| {
                let page = mix.new_page(Arc::new(EMPTY), grid);
                match mix.page_mut(at, grid) {
                    Some(place) => {
                        *place = page;
                        Some(page)
                    }
                    // There is a cell for all that any of them has.
                    None => {
                        mix.free.push(page);
                        None
                    }
                }
            });
            // What stays as it is does not have to go to the graphics card again.
            if let Some(page) =
                page.filter(|page| !Arc::ptr_eq(&mix.pages[*page as usize - 1], &values))
            {
                mix.write(page, values);
            }
        }
        if mix.floor.is_some() {
            let mut dug: BTreeSet<_> = cells.iter().map(|at| (0, *at)).collect();
            let finest = dirty.iter().filter(|(_, grid)| *grid == 2);
            dug.extend(finest.map(|(at, _)| (2, *at)));
            // One that goes through a bone by itself still does.
            mix.begin();
            let lifted = mix.lift(&dug, |_, at, grid| {
                let mut least = Box::new([f32::INFINITY; PAGE]);
                for (clay, weight) in &terms {
                    let own = clay.heights(at, grid, false);
                    let both = least.iter_mut().zip(&*own);
                    both.for_each(|(least, own)| *least = least.min(weight * own));
                }
                least
            });
            mix.patch = Patch::default();
            let lifted = lifted.into_iter().map(|(grid, at)| (at, grid as u8));
            self.lifted.extend(lifted);
        }
        mix.measure();
        self.mix.clone()
    }
}

impl Clay {
    /// Gets a cell for each coarse brick that the other has, and what that knows better
    /// about the mold. `is_plain` tells that the other is what the mix was made from.
    fn take_in(&mut self, other: &Self, is_plain: bool) {
        let ends = |clay: &Self| [0, 1, 2].map(|i| clay.first[i] + clay.size[i] as i32);
        let (end, other_end) = (ends(self), ends(other));
        let first = [0, 1, 2].map(|i| self.first[i].min(other.first[i]));
        let end = [0, 1, 2].map(|i| end[i].max(other_end[i]));
        let size = [0, 1, 2].map(|i| (end[i] - first[i]) as usize);
        if first != self.first || size != self.size {
            self.lay_out(first, size);
        }
        for slot in 0..other.index.len() {
            let Some(cell) = other.index[slot].checked_sub(1) else {
                continue;
            };
            let cell = &other.cells[cell as usize];
            let at = other.brick_of(slot);
            let Some(slot) = self.slot(at) else {
                continue;
            };
            let theirs = &other.pages[cell.base as usize - 1];
            let Some(own) = self.index[slot].checked_sub(1) else {
                let base = self.new_page(theirs.clone(), 0);
                // The mold is no clay.
                let i = base as usize - 1;
                (self.highs[i], self.lows[i], self.slopes[i]) = (0.0, 0.0, 0.0);
                self.cells.push(Cell {
                    base,
                    height: 0,
                    fine: [0; CHILDREN],
                    finest: 0,
                    ..cell.clone()
                });
                self.index[slot] = self.cells.len() as u32;
                continue;
            };
            let own = &mut self.cells[own as usize];
            let i = own.base as usize - 1;
            let is_other = !Arc::ptr_eq(&self.pages[i], theirs);
            let is_better = cell.is_exact && !own.is_exact;
            let is_newer = is_plain && cell.is_exact == own.is_exact;
            if is_other && (is_better || is_newer) {
                self.pages[i] = theirs.clone();
                self.stamps[i] = self.clock;
                own.is_exact = cell.is_exact;
            }
            if is_plain {
                own.margin = cell.margin;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::{Brush, CrossSection, Field, Part, Scar, TaperedCapsule};

    fn body() -> Field {
        let [from, to] = [0.0, 0.5].map(|x| Vec3::new(x, 0.0, 0.0));
        let section = [CrossSection::default(); 2];
        let limb = TaperedCapsule::new(from, to, 0.1, 0.08, Vec3::Z, section);
        Field::new(vec![Part {
            name: "limb".into(),
            rest: limb.clone(),
            posed: limb,
            softness: 0.0,
            detail: None,
            is_muscle: false,
            continues: false,
            is_secondary: false,
            rooting: crate::Rooting::GoesOn,
        }])
    }

    fn top(x: f32) -> Vec3 {
        let from = Vec3::new(x, 0.4, 0.0);
        body().raycast(from, -Vec3::Y).expect("it is below")
    }

    /// A stroke along the top of the limb.
    fn stroke(clay: &Clay, brush: Brush, from: f32, to: f32, slider: Option<&str>) -> Vec<Scar> {
        let mut scar = Scar::sculpting(brush, 0.03, 0.6);
        for i in 0..=30 {
            let x = from + (to - from) * i as f32 / 30.0;
            scar.extend(clay.bind(top(x)));
        }
        vec![scar.on_slider(slider.map(Arc::from))]
    }

    fn height(clay: &Clay, x: f32) -> f32 {
        let q = top(x);
        clay.height(q, clay.mold.distance(q), false)
    }

    #[test]
    fn sheets_add_up_as_their_sliders_say() {
        let rest = body();
        let mut plain = Clay::new(rest.clone());
        let strokes = vec![
            stroke(&plain, Brush::Clay, 0.1, 0.25, None),
            stroke(&plain, Brush::Clay, 0.2, 0.4, Some("lumpy")),
            stroke(&plain, Brush::Inflate, 0.05, 0.15, Some("warty")),
        ];
        plain.follow(&rest, &strokes);
        assert_eq!(plain.strokes.len(), 1);
        let plain = Arc::new(plain);
        let sheet = |name: &str| {
            let mut sheet = plain.sheet(name.into());
            assert!(sheet.follow_here(&strokes, &|| false));
            assert_eq!(sheet.strokes.len(), 1);
            assert!(sheet.is_sheet_of(&plain) && sheet.holds(&strokes));
            Arc::new(sheet)
        };
        let [lumpy, warty] = ["lumpy", "warty"].map(sheet);
        let own = [0.12, 0.22, 0.3].map(|x| height(&plain, x));
        let lump = [0.12, 0.22, 0.3].map(|x| height(&lumpy, x));
        let wart = [0.12, 0.22, 0.3].map(|x| height(&warty, x));
        assert!(own[0] > 1e-3 && lump[2] > 1e-3 && wart[0] > 1e-3 && lump[0] == 0.0);

        let mut stack = Stack::new(&plain);
        let check = |stack: &mut Stack, a: f32, b: f32| {
            let mix = stack.wear(&plain, &[(&lumpy, a), (&warty, b)]);
            for i in 0..3 {
                let sum = own[i] + a * lump[i] + b * wart[i];
                let found = height(&mix, [0.12, 0.22, 0.3][i]);
                assert!(
                    (found - sum).abs() < 1e-5,
                    "{found} for {sum} at {i}, {a} {b}"
                );
            }
            mix
        };
        let full = check(&mut stack, 1.0, 1.0);
        assert!(full.high() > plain.high());
        let made = full.made();
        drop(full);
        check(&mut stack, 0.5, 1.0);
        check(&mut stack, -1.0, 0.25);
        let bare = check(&mut stack, 0.0, 0.0);
        // It is still the same clay to whoever has it, with only some pages that are new.
        assert_eq!(bare.made(), made);
        assert!((bare.high() - plain.high()).abs() < 1e-6);
        let stamps = bare.stamps().to_vec();
        drop(bare);
        let again = check(&mut stack, 0.0, 0.0);
        assert_eq!(again.stamps(), stamps);
        drop(again);
        let lumps = check(&mut stack, 1.0, 0.0);
        let new = lumps.stamps().iter().zip(&stamps).filter(|(a, b)| a != b);
        let new = new.count();
        assert!(new > 0 && new < lumps.pages().len() / 2, "{new}");
    }

    #[test]
    fn a_stack_follows_what_is_sculpted_under_it() {
        let rest = body();
        let mut plain = Clay::new(rest.clone());
        let mut strokes = vec![stroke(&plain, Brush::Clay, 0.2, 0.4, Some("lumpy"))];
        plain.follow(&rest, &strokes);
        let mut lumpy = plain.sheet("lumpy".into());
        assert!(lumpy.follow_here(&strokes, &|| false));
        let mut stack = Stack::new(&plain);
        let lump = height(&lumpy, 0.3);
        let mix = stack.wear(&plain, &[(&lumpy, 1.0)]);
        assert!((height(&mix, 0.3) - lump).abs() < 1e-5);
        drop(mix);

        // More on the body itself, where nothing was before, and on the sheet.
        strokes.push(stroke(&plain, Brush::Clay, 0.28, 0.45, None));
        plain.follow(&rest, &strokes);
        let own = height(&plain, 0.3);
        assert!(own > 1e-3);
        let mix = stack.wear(&plain, &[(&lumpy, 0.5)]);
        assert!((height(&mix, 0.3) - own - 0.5 * lump).abs() < 1e-5);
        drop(mix);
        strokes.push(stroke(&plain, Brush::Clay, 0.25, 0.35, Some("lumpy")));
        assert!(lumpy.follow_here(&strokes, &|| false));
        let more = height(&lumpy, 0.3);
        assert!(more > lump + 1e-3);
        let mix = stack.wear(&plain, &[(&lumpy, 1.0)]);
        assert!((height(&mix, 0.3) - own - more).abs() < 1e-5);
        drop(mix);

        // Taking strokes back takes pages away.
        strokes.truncate(1);
        plain.follow(&rest, &strokes);
        assert!(lumpy.follow_here(&strokes, &|| false));
        let mix = stack.wear(&plain, &[(&lumpy, 1.0)]);
        assert!((height(&mix, 0.3) - lump).abs() < 1e-5);
        drop(mix);
        // Without the sheet it is as bare as the body.
        let mix = stack.wear(&plain, &[]);
        assert!(mix.is_bare() && height(&mix, 0.3) == 0.0);
    }
}
