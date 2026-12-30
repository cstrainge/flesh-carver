//! Clay as bytes, for keeping it instead of doing all its strokes again.
//!
//! Neighbors on a page are much alike, so each number is kept as the difference from what
//! the ones before it suggest, and the bytes that are mostly the same go next to each other.
//! That says nothing in fewer bytes yet, but anything that compresses likes it.

use super::{
    Arc, CHILDREN, Cell, Clay, EMPTY, Field, MOST_BRICKS, NODES, PAGE, STRIDES, Scar, Vec3, spread,
    steepest,
};

/// How many pages go together.
const PAGES: usize = 1024;
/// Parts of a voxel that the mold's distance is kept in.
const PARTS: f32 = 4096.0;
const HEAD: usize = 13;
/// Numbers for a cell: where it is, its margin and its pages.
const CELL: usize = 5 + CHILDREN;

impl Clay {
    /// How many pieces [`pack`](Self::pack) makes of it.
    pub fn pieces(&self) -> usize {
        1 + self.pages.len().div_ceil(PAGES)
    }

    /// One of the pieces. Together they are all but the body and the strokes.
    pub fn pack(&self, piece: usize) -> Vec<u8> {
        let Some(first) = piece.checked_sub(1).map(|i| i * PAGES) else {
            return self.pack_cells();
        };
        let is_mold = self.which_are_mold();
        let mut bytes = Vec::new();
        for (i, page) in self.pages.iter().enumerate().skip(first).take(PAGES) {
            if is_mold[i] {
                let parts = PARTS / self.voxel;
                let whole = page.map(|value| (value * parts).round() as i32);
                put_page(&mut bytes, &whole, 4);
                continue;
            }
            let most = page
                .iter()
                .fold(0.0f32, |most, value| most.max(value.abs()));
            bytes.extend(most.to_le_bytes());
            if most > 0.0 {
                let whole = page.map(|value| (value / most * 32767.0).round() as i32);
                put_page(&mut bytes, &whole, 2);
            }
        }
        bytes
    }

    /// Clay on a body at rest from the pieces that it was packed in, with the strokes that
    /// are in it. `None` if they do not go together.
    pub fn unpack(
        rest: &Field,
        strokes: &[Vec<Scar>],
        pieces: usize,
        piece: impl Fn(usize) -> Option<Vec<u8>> + Sync,
    ) -> Option<Self> {
        let mut clay = Self::new(rest.clone());
        let numbers = piece(0)?;
        let mut numbers = numbers.as_chunks::<4>().0.iter().copied();
        let mut number = || numbers.next().map(u32::from_le_bytes);
        let voxel = f32::from_bits(number()?);
        if voxel != clay.voxel {
            clay = Self::with_voxel(clay.mask, clay.mold, voxel);
        }
        // It is not where a new one would be if the body changed under it.
        clay.low = Vec3::from_array([number()?, number()?, number()?].map(f32::from_bits));
        let size = [number()?, number()?, number()?].map(|n| n as usize);
        let [cells, tables, pages] = [number()?, number()?, number()?].map(|n| n as usize);
        let bricks = size.iter().try_fold(1usize, |all, n| all.checked_mul(*n))?;
        if bricks > MOST_BRICKS.max(clay.index.len()) || pieces != 1 + pages.div_ceil(PAGES) {
            return None;
        }
        clay.first = [number()?, number()?, number()?].map(|n| n as i32);
        clay.size = size;
        clay.index = vec![0; bricks];
        for _ in 0..cells {
            let slot = number()? as usize;
            let margin = number()? as i32;
            let [base, height, finest] = [number()?, number()?, number()?];
            let mut fine = [0; CHILDREN];
            for page in &mut fine {
                *page = number()?;
            }
            let numbers = [base, height].into_iter().chain(fine);
            let has_all = numbers.max()? as usize <= pages && finest as usize <= tables;
            if base == 0 || !has_all {
                return None;
            }
            clay.cells.push(Cell {
                base,
                height,
                fine,
                finest,
                margin,
                is_exact: margin >= 0,
            });
            *clay.index.get_mut(slot)? = clay.cells.len() as u32;
        }

        for _ in 0..tables {
            let mut table = [0; CHILDREN];
            for entry in &mut table {
                *entry = number()?;
            }
            clay.tables.push(table);
        }

        // Pages that no brick has are free.
        let empty = Arc::new(EMPTY);
        clay.pages = (0..pages).map(|_| empty.clone()).collect();
        let is_mold = clay.which_are_mold();
        let mut is_used = is_mold.clone();
        let mut grids = vec![0; pages];
        for cell in &clay.cells {
            for page in cell.fine.iter().filter(|page| **page > 0) {
                grids[*page as usize - 1] = 1;
                is_used[*page as usize - 1] = true;
            }
            for table in clay.table(cell.finest).into_iter().flatten() {
                let finest = clay.table(*table).into_iter().flatten();
                for page in finest.filter(|page| **page > 0) {
                    *grids.get_mut(*page as usize - 1)? = 2;
                    is_used[*page as usize - 1] = true;
                }
            }
            if cell.height > 0 {
                is_used[cell.height as usize - 1] = true;
            }
        }
        clay.grids = grids;
        let which: Vec<_> = (1..pieces).collect();
        let read = spread(&which, |i| {
            let bytes = piece(*i)?;
            let first = (i - 1) * PAGES;
            let mut bytes = &bytes[..];
            let is_mold = is_mold[first..].iter().take(PAGES);
            let pages = is_mold.enumerate().map(|(i, is_mold)| {
                if *is_mold {
                    let whole = take_page(&mut bytes, 4)?;
                    return Some((whole.map(|n| n as f32 * (voxel / PARTS)), [0.0; 3]));
                }
                let most = f32::from_le_bytes(*bytes.split_off(..4)?.first_chunk()?);
                if most == 0.0 {
                    return Some((EMPTY, [0.0; 3]));
                }
                let whole = take_page(&mut bytes, 2)?;
                let page = whole.map(|n| f32::from(n as i16) / 32767.0 * most);
                let high = page.iter().fold(0.0, |high: f32, v| high.max(*v));
                let low = page.iter().fold(0.0, |low: f32, v| low.min(*v));
                let step = clay.step(clay.grids[first + i].into());
                Some((page, [high, low, steepest(&page) / step]))
            });
            let pages = pages.map(|page| page.map(|(page, most)| (Arc::new(page), most)));
            pages.collect::<Option<Vec<_>>>()
        });
        let read: Option<Vec<_>> = read.into_iter().collect();
        clay.pages.clear();
        for (page, [high, low, slope]) in read?.into_iter().flatten() {
            clay.pages.push(page);
            clay.highs.push(high);
            clay.lows.push(low);
            clay.slopes.push(slope);
        }
        clay.stamps = vec![clay.clock; pages];
        clay.births = vec![clay.clock; pages];
        clay.free = (1..=pages as u32)
            .filter(|page| !is_used[*page as usize - 1])
            .collect();
        let tight = rest.tight(strokes);
        let tasks = clay.tasks(Some(rest), tight.as_ref(), rest.creases(), strokes);
        let tasks = tasks.into_iter();
        clay.floor = clay.floor_for(Some(rest), strokes);
        clay.strokes = tasks.map(|task| (task.deed(), None)).collect();
        clay.measure();
        Some(clay)
    }

    fn pack_cells(&self) -> Vec<u8> {
        let [x, y, z] = self.size.map(|n| n as u32);
        let count = [self.cells.len(), self.tables.len(), self.pages.len()].map(|n| n as u32);
        let mut numbers = Vec::with_capacity(HEAD + CELL * self.cells.len());
        numbers.push(self.voxel.to_bits());
        numbers.extend(self.low.to_array().map(f32::to_bits));
        numbers.extend([x, y, z]);
        numbers.extend(count);
        numbers.extend(self.first.map(|n| n as u32));
        let mut slots = vec![0; self.cells.len()];
        for (slot, cell) in self.index.iter().enumerate().filter(|(_, cell)| **cell > 0) {
            slots[*cell as usize - 1] = slot as u32;
        }
        for (slot, cell) in slots.into_iter().zip(&self.cells) {
            numbers.extend([
                slot,
                cell.margin as u32,
                cell.base,
                cell.height,
                cell.finest,
            ]);
            numbers.extend(cell.fine);
        }
        numbers.extend(self.tables.as_flattened());
        numbers.into_iter().flat_map(u32::to_le_bytes).collect()
    }

    fn which_are_mold(&self) -> Vec<bool> {
        let mut is_mold = vec![false; self.pages.len()];
        for cell in &self.cells {
            is_mold[cell.base as usize - 1] = true;
        }
        is_mold
    }

    /// Whether it was made on just this body.
    pub fn is_on(&self, rest: &Field) -> bool {
        let mut rest = rest.clone().without_shortcuts();
        rest.set_clay(None);
        let text = |mold: &Field| format!("{:?}", mold.clone().without_shortcuts());
        self.mold
            .body()
            .is_some_and(|mold| text(mold) == format!("{rest:?}"))
    }
}

/// What the numbers before the one at `i` suggest for it.
fn guess(page: &[i32; PAGE], i: usize) -> i32 {
    let node = Node::new(i);
    let mut sum = 0i32;
    for corner in 1..8 {
        if let Some(back) = node.back(corner) {
            let value = page[i - back];
            let is_plus = corner.count_ones() % 2 == 1;
            sum = sum.wrapping_add(if is_plus { value } else { value.wrapping_neg() });
        }
    }
    sum
}

/// Which node of a page a number is for.
struct Node([usize; 3]);

impl Node {
    fn new(i: usize) -> Self {
        Self([i % NODES, i / NODES % NODES, i / NODES / NODES])
    }

    /// How many numbers ago the node one back along some of the axes was, if there is one.
    fn back(&self, axes: usize) -> Option<usize> {
        let mut back = 0;
        for (axis, stride) in STRIDES.iter().enumerate() {
            if axes >> axis & 1 == 1 {
                if self.0[axis] == 0 {
                    return None;
                }
                back += stride;
            }
        }
        Some(back)
    }
}

/// Adds a page with the lowest `count` bytes of each number.
fn put_page(bytes: &mut Vec<u8>, page: &[i32; PAGE], count: usize) {
    let off: Vec<_> = (0..PAGE)
        .map(|i| {
            let off = page[i].wrapping_sub(guess(page, i));
            // Small ones are small bytes, below zero too.
            let off = if count == 2 {
                i32::from(off as i16)
            } else {
                off
            };
            (off << 1) ^ (off >> 31)
        })
        .collect();
    for byte in 0..count {
        bytes.extend(off.iter().map(|off| (off >> (8 * byte)) as u8));
    }
}

fn take_page(bytes: &mut &[u8], count: usize) -> Option<[i32; PAGE]> {
    let taken = bytes.split_off(..count * PAGE)?;
    let mut page = [0; PAGE];
    for i in 0..PAGE {
        let mut off = 0u32;
        for byte in 0..count {
            off |= u32::from(taken[i + byte * PAGE]) << (8 * byte);
        }
        let off = (off >> 1) as i32 ^ -((off & 1) as i32);
        let value = guess(&page, i).wrapping_add(off);
        page[i] = if count == 2 {
            i32::from(value as i16)
        } else {
            value
        };
    }
    Some(page)
}
