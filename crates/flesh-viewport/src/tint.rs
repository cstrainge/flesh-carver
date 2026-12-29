//! Hands what a creature's looks come to to the graphics card.

use std::sync::Arc;

use flesh_kernel::Field;
use flesh_mesh::{BRICK_NODES as NODES, Brick, Tint};
use wgpu::util::{DeviceExt, TextureDataOrder};

/// How wide the image with the table is. The same as in `viewport.wgsl`.
const WIDTH: usize = 1024;
/// What comes before the table in it.
const HEAD: usize = 2;

/// The images that `tinted` in `viewport.wgsl` reads.
///
/// The first has a table of where each brick is. It starts with the size of a brick, the number of
/// slots less one, and how many bricks lie next to each other in the other two. An entry says which
/// brick it is, on which plate, and which one it is in there, counted from 1.
pub(crate) struct TintLayer {
    /// The table, then the colors, and then how rough and metallic they are.
    views: [wgpu::TextureView; 3],
    known: Option<(Arc<Tint>, Vec<Arc<str>>)>,
}

impl TintLayer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            views: views(device, queue, None, &[]),
            known: None,
        }
    }

    pub fn views(&self) -> &[wgpu::TextureView; 3] {
        &self.views
    }

    /// Catches up with the looks of a creature in some pose.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        tint: Option<&Arc<Tint>>,
        flesh: &Field,
    ) {
        let tint = tint.filter(|tint| !tint.bricks.is_empty());
        let plates = flesh.plates().iter().map(|plate| plate.name.clone());
        let plates: Vec<_> = plates.collect();
        let is_known = match (&self.known, tint) {
            (Some((known, names)), Some(tint)) => Arc::ptr_eq(known, tint) && *names == plates,
            (None, None) => true,
            _ => false,
        };
        if is_known {
            return;
        }
        self.views = views(device, queue, tint, &plates);
        self.known = tint.map(|tint| (tint.clone(), plates));
    }
}

/// The two words that say which brick something is. Bricks this far apart are never on one
/// creature.
fn key(at: [i32; 3], plate: u32) -> [u32; 2] {
    let [x, y, z] = at.map(|n| (n & 1023) as u32);
    [x | y << 10 | z << 20, plate << 20]
}

/// The same as `tint_slot` in `viewport.wgsl`.
fn slot(key: [u32; 2]) -> u32 {
    let mixed = key[0].wrapping_mul(0x9e37_79b1) ^ (key[1] >> 20).wrapping_mul(0x85eb_ca77);
    mixed ^ mixed >> 15
}

fn views(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tint: Option<&Arc<Tint>>,
    plates: &[Arc<str>],
) -> [wgpu::TextureView; 3] {
    // A brick on a plate that does not show has nowhere to go.
    let on = |brick: &Brick| match &brick.plate {
        None => Some(0),
        Some(name) => plates
            .iter()
            .position(|plate| plate == name)
            .map(|i| i as u32 + 1),
    };
    let bricks = tint.iter().flat_map(|tint| &tint.bricks);
    let bricks: Vec<_> = bricks
        .filter_map(|brick| Some((brick, on(brick)?)))
        .collect();
    let most = device.limits().max_texture_dimension_3d as usize / NODES;
    let wide = (1..most)
        .find(|n| n * n * n >= bricks.len())
        .unwrap_or(most);
    let deep = bricks.len().div_ceil(wide * wide).clamp(1, most);
    let slots = (2 * bricks.len()).next_power_of_two().max(WIDTH);
    let mut table = vec![[0u32; 2]; (HEAD + slots).next_multiple_of(WIDTH)];
    if let Some(tint) = tint {
        table[0] = [tint.side().to_bits(), slots as u32 - 1];
        table[1] = [wide as u32, deep as u32];
    }
    let row = wide * NODES;
    let mut images = [0, 1].map(|_| vec![[0u8; 4]; row * row * deep * NODES]);
    for (i, (brick, plate)) in bricks.iter().take(wide * wide * deep).enumerate() {
        let key = key(brick.at, *plate);
        let mut at = slot(key) as usize & (slots - 1);
        while table[HEAD + at][1] != 0 {
            at = (at + 1) & (slots - 1);
        }
        table[HEAD + at] = [key[0], key[1] | (i as u32 + 1)];
        let corner = [i % wide, i / wide % wide, i / wide / wide].map(|n| n * NODES);
        for (image, nodes) in images.iter_mut().zip([&brick.colors, &brick.surfaces]) {
            for (line, nodes) in nodes.chunks(NODES).enumerate() {
                let (y, z) = (corner[1] + line % NODES, corner[2] + line / NODES);
                let start = corner[0] + row * (y + row * z);
                image[start..start + NODES].copy_from_slice(nodes);
            }
        }
    }
    let make = |label, size: [usize; 3], format, bytes: &[u8]| {
        let [width, height, depth_or_array_layers] = size.map(|n| n as u32);
        let is_flat = depth_or_array_layers == 1 && format == wgpu::TextureFormat::Rg32Uint;
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: if is_flat {
                    wgpu::TextureDimension::D2
                } else {
                    wgpu::TextureDimension::D3
                },
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            TextureDataOrder::LayerMajor,
            bytes,
        );
        texture.create_view(&Default::default())
    };
    let size = [row, row, deep * NODES];
    let [colors, surfaces] = &images;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    [
        make(
            "looks",
            [WIDTH, table.len() / WIDTH, 1],
            wgpu::TextureFormat::Rg32Uint,
            bytemuck::cast_slice(&table),
        ),
        make("look colors", size, format, bytemuck::cast_slice(colors)),
        make(
            "look surfaces",
            size,
            format,
            bytemuck::cast_slice(surfaces),
        ),
    ]
}
