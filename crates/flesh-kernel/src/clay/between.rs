//! Going from some clay to other clay without doing any strokes again.
//!
//! While a slider of the creature moves, the strokes that belong to it fade in and out. To do
//! them again takes far longer than there is time for, so what is seen is a mix of clay with
//! more and with less of them.

use std::collections::HashMap;

use rayon::prelude::*;

use super::{Arc, CHILDREN, Cell, Clay, EMPTY, FINER, MADE, Ordering, Page, Scar};

/// Clay for several places of a slider, and for all that is between them.
#[derive(Clone, Debug)]
pub struct Between {
    /// Where on the slider there is clay to mix, from low to high.
    knots: Vec<f32>,
    /// What is different, with a page for each knot. No page is an empty one.
    pages: Vec<(u32, Vec<Option<Arc<Page>>>)>,
    mix: Arc<Clay>,
}

impl Between {
    /// Does the strokes as they are at each of these places of the slider, from low to high,
    /// on the body that `clay` is on. Returns `None` if `stop` says so before that is done,
    /// or if the clay does not go together.
    pub fn new(
        clay: &Clay,
        knots: &[(f32, Vec<Vec<Scar>>)],
        stop: &dyn Fn() -> bool,
    ) -> Option<Self> {
        let mut last = clay.clone();
        let mut clays: Vec<Clay> = Vec::new();
        for (_, strokes) in knots {
            if !last.catch_up(None, strokes, stop) {
                return None;
            }
            clays.push(last.clone());
        }
        let is_even = |other: &Clay| other.voxel == last.voxel && other.low == last.low;
        if clays.is_empty() || !clays.iter().all(is_even) {
            return None;
        }
        let mut mix = clays[0].clone();
        // Nothing is sculpted on it.
        mix.strokes.clear();
        mix.make_way(&clays[1..]);
        let mut places: HashMap<([i32; 3], usize), Vec<Option<Arc<Page>>>> = HashMap::new();
        for (i, clay) in clays.iter().enumerate() {
            clay.each_page(|at, grid, page| {
                let pages = places.entry((at, grid));
                let pages = pages.or_insert_with(|| vec![None; clays.len()]);
                pages[i] = Some(clay.pages[page as usize - 1].clone());
            });
        }
        places.retain(|_, pages| {
            let is_first = |page: &Option<Arc<Page>>| match (page, &pages[0]) {
                (Some(page), Some(first)) => Arc::ptr_eq(page, first),
                (page, first) => page.is_none() && first.is_none(),
            };
            !pages.iter().all(is_first)
        });
        let mut pages = Vec::with_capacity(places.len());
        for ((at, grid), knots) in places {
            let page = match mix.page_at(at, grid) {
                Some(page) => page,
                None => {
                    let page = mix.new_page(Arc::new(EMPTY), grid);
                    *mix.page_mut(at, grid)? = page;
                    page
                }
            };
            pages.push((page, knots));
        }
        // Whoever has a copy of the other clay must not take this for the same.
        let made = MADE.fetch_add(1 << 32, Ordering::Relaxed);
        (mix.clock, mix.made) = (made, made);
        mix.stamps.fill(made);
        mix.laid = made;
        Some(Self {
            knots: knots.iter().map(|(at, _)| *at).collect(),
            pages,
            mix: Arc::new(mix),
        })
    }

    /// Mixes the clay for this place of the slider. That is faster if nobody holds the last
    /// one anymore.
    pub fn go_to(&mut self, at: f32) -> Arc<Clay> {
        let last = self.knots.len() - 1;
        let next = self.knots.iter().position(|knot| *knot >= at);
        let next = next.unwrap_or(last).max(1).min(last);
        let before = next.saturating_sub(1);
        let [from, to] = [before, next].map(|i| self.knots[i]);
        let share = match to - from {
            0.0 => 0.0,
            span => ((at - from) / span).clamp(0.0, 1.0),
        };
        let mixed = self.pages.par_iter().map(|(page, knots)| {
            let [a, b] = [before, next].map(|i| knots[i].as_ref());
            let values = match (a, b) {
                (Some(a), Some(b)) if Arc::ptr_eq(a, b) => a.clone(),
                (Some(a), _) if share == 0.0 => a.clone(),
                (_, Some(b)) if share == 1.0 => b.clone(),
                _ => {
                    let [a, b] = [a, b].map(|page| page.map_or(&EMPTY, |page| &**page));
                    Arc::new(std::array::from_fn(|i| a[i] + share * (b[i] - a[i])))
                }
            };
            (*page, values)
        });
        let mixed: Vec<_> = mixed.collect();
        let mix = Arc::make_mut(&mut self.mix);
        mix.clock += 1;
        for (page, values) in mixed {
            // What stays as it is does not have to go to the graphics card again.
            if !Arc::ptr_eq(&mix.pages[page as usize - 1], &values) {
                mix.write(page, values);
            }
        }
        mix.measure();
        self.mix.clone()
    }
}

impl Clay {
    /// Gets a cell for each coarse brick that one of the others has.
    fn make_way(&mut self, others: &[Self]) {
        let ends = |clay: &Self| [0, 1, 2].map(|i| clay.first[i] + clay.size[i] as i32);
        let mut first = self.first;
        let mut end = ends(self);
        for other in others {
            let other_end = ends(other);
            first = [0, 1, 2].map(|i| first[i].min(other.first[i]));
            end = [0, 1, 2].map(|i| end[i].max(other_end[i]));
        }
        self.lay_out(first, [0, 1, 2].map(|i| (end[i] - first[i]) as usize));
        for other in others {
            for slot in 0..other.index.len() {
                let Some(cell) = other.index[slot].checked_sub(1) else {
                    continue;
                };
                let cell = &other.cells[cell as usize];
                let at = other.brick_of(slot);
                if self.cell_at(at).is_some() {
                    continue;
                }
                let Some(slot) = self.slot(at) else {
                    continue;
                };
                let base = self.new_page(other.pages[cell.base as usize - 1].clone(), 0);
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
            }
        }
    }

    /// Goes by all pages with clay on them: the brick that each is for, and its grid.
    pub(super) fn each_page(&self, mut see: impl FnMut([i32; 3], usize, u32)) {
        let inside = |at: [i32; 3], child: usize| {
            let step = [child % FINER, child / FINER % FINER, child / FINER / FINER];
            [0, 1, 2].map(|i| at[i] * FINER as i32 + step[i] as i32)
        };
        for (slot, cell) in self.index.iter().enumerate() {
            let Some(cell) = cell.checked_sub(1).map(|cell| &self.cells[cell as usize]) else {
                continue;
            };
            let at = self.brick_of(slot);
            if cell.height > 0 {
                see(at, 0, cell.height);
            }
            for (i, page) in cell.fine.iter().enumerate().filter(|(_, page)| **page > 0) {
                see(inside(at, i), 1, *page);
            }
            for (i, table) in self.table(cell.finest).into_iter().flatten().enumerate() {
                for (k, page) in self.table(*table).into_iter().flatten().enumerate() {
                    if *page > 0 {
                        see(inside(inside(at, i), k), 2, *page);
                    }
                }
            }
        }
    }
}
