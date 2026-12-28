use std::{
    collections::HashMap,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU32, Ordering},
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
    pub cell: f32,
    blocks: RwLock<HashMap<[i32; 3], Arc<Block>>>,
}

/// Measured distances as bits. Those that nobody asked for yet are [`UNKNOWN`].
type Block = [AtomicU32; CORNERS * CORNERS * CORNERS];

const UNKNOWN: u32 = u32::MAX;

impl Quick {
    pub fn new(cell: f32) -> Self {
        Self {
            cell,
            blocks: RwLock::default(),
        }
    }

    pub fn distance(&self, p: Vec3, measure: impl Fn(Vec3) -> f32) -> f32 {
        let at = p / self.cell;
        let low = at.floor();
        if !low.is_finite() || low.abs().max_element() > 1e6 {
            return measure(p);
        }
        let part = at - low;
        let low = low.as_ivec3();
        let first = low.to_array().map(|v| v.div_euclid(SIDE));
        let own = low.to_array().map(|v| v.rem_euclid(SIDE) as usize);
        let block = self.block(first);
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
        blend(side(0), side(1), part.z)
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
