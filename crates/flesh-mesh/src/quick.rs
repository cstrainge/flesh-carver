use crate::maps::HashMap;
use std::{
    cell::RefCell,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
};

use flesh_kernel::Vec3;

/// Cells along each side of a block.
const SIDE: i32 = 8;
/// Corners along it. Blocks next to each other both have those between them.
const CORNERS: usize = SIDE as usize + 1;

/// Distances that are only measured once, at the corners of small cubes. Between them, they
/// are blended. That is close enough to move points around, and much faster for creatures
/// of many parts.
pub(crate) struct Quick {
    cell: f32,
    /// Tells it apart from all others, also from those that are gone.
    id: u64,
    blocks: RwLock<HashMap<[i32; 3], Arc<Block>>>,
    /// Spheres with something finer in them, such as a face on a whole body, and smaller cubes
    /// for those.
    finer: Vec<(Vec3, f32, Self)>,
}

/// Measured distances as bits. Those that nobody asked for yet are [`UNKNOWN`].
type Block = [AtomicU32; CORNERS * CORNERS * CORNERS];

const UNKNOWN: u32 = u32::MAX;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// How many blocks each thread keeps at hand. A power of two.
const AT_HAND: usize = 256;

/// A block, with whose it is and where.
type Held = Option<(u64, [i32; 3], Arc<Block>)>;

thread_local! {
    /// Blocks that a thread used last. If all of them asked for the same lock every time, they
    /// would mostly wait for each other.
    static HELD: RefCell<Vec<Held>> = RefCell::new(vec![None; AT_HAND]);
}

impl Quick {
    pub fn new(cell: f32) -> Self {
        Self {
            cell,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            blocks: RwLock::default(),
            finer: Vec::new(),
        }
    }

    /// The same with smaller cubes in a sphere.
    pub fn finer(mut self, center: Vec3, radius: f32, cell: f32) -> Self {
        if cell < self.cell {
            self.finer.push((center, radius, Self::new(cell)));
        }
        self
    }

    fn finest(&self, p: Vec3) -> &Self {
        let mut finer = self.finer.iter();
        let is_in = |(center, radius, _): &&(Vec3, f32, Self)| p.distance(*center) < *radius;
        finer.find(is_in).map_or(self, |(.., finer)| finer)
    }

    /// How large the cubes at a point are.
    pub fn cell(&self, p: Vec3) -> f32 {
        self.finest(p).cell
    }

    pub fn distance(&self, p: Vec3, measure: impl Fn(Vec3) -> f32) -> f32 {
        self.finest(p).blended(p, measure)
    }

    fn blended(&self, p: Vec3, measure: impl Fn(Vec3) -> f32) -> f32 {
        let at = p / self.cell;
        let low = at.floor();
        if !low.is_finite() || low.abs().max_element() > 1e6 {
            return measure(p);
        }
        let part = at - low;
        let low = low.as_ivec3();
        let first = low.to_array().map(|v| v.div_euclid(SIDE));
        let own = low.to_array().map(|v| v.rem_euclid(SIDE) as usize);
        let (place, block) = self.held(first);
        let corner = |x: usize, y: usize, z: usize| {
            let place = ((own[2] + z) * CORNERS + own[1] + y) * CORNERS + own[0] + x;
            let known = block[place].load(Ordering::Relaxed);
            if known != UNKNOWN {
                return f32::from_bits(known);
            }
            let step = glam::IVec3::new(x as i32, y as i32, z as i32);
            let value = measure((low + step).as_vec3() * self.cell);
            block[place].store(value.to_bits(), Ordering::Relaxed);
            value
        };
        let blend = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let row = |y, z| blend(corner(0, y, z), corner(1, y, z), part.x);
        let side = |z| blend(row(0, z), row(1, z), part.y);
        let blended = blend(side(0), side(1), part.z);
        HELD.with_borrow_mut(|held| held[place] = Some((self.id, first, block)));
        blended
    }

    /// Takes a block from what the thread has at hand, which saves counting who has it.
    fn held(&self, first: [i32; 3]) -> (usize, Arc<Block>) {
        let mixed = first.iter().fold(self.id as u32, |mixed, v| {
            (mixed ^ *v as u32)
                .wrapping_mul(0x9e37_79b1)
                .rotate_left(15)
        });
        let place = mixed as usize % AT_HAND;
        let held = HELD.with_borrow_mut(|held| held[place].take());
        let block = match held {
            Some((id, at, block)) if (id, at) == (self.id, first) => block,
            _ => self.block(first),
        };
        (place, block)
    }

    fn block(&self, first: [i32; 3]) -> Arc<Block> {
        let known = self
            .blocks
            .read()
            .expect("nobody panics")
            .get(&first)
            .cloned();
        known.unwrap_or_else(|| {
            let mut blocks = self.blocks.write().expect("nobody panics");
            let new = || Arc::new(std::array::from_fn(|_| AtomicU32::new(UNKNOWN)));
            blocks.entry(first).or_insert_with(new).clone()
        })
    }
}
