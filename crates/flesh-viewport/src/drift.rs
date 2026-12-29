//! Hands how far skin has moved to the graphics card, on its own and pressed by the floor.

use std::sync::Arc;

use flesh_kernel::{Drift, Field, Press, Vec3};
use wgpu::util::{DeviceExt, TextureDataOrder};

/// How many places are compared to find out where skin has moved, at most, along each side.
const SPOTS: f32 = 20.0;
/// Skin that moved less than this share of the creature's size stays as it was drawn. It adds
/// up until it is more.
const STILL: f32 = 2e-4;
/// How often in a row flesh on the floor that hardly moved can be left as it was drawn.
const MOST_SKIPS: usize = 8;

/// Where skin is that is not where the bones have it.
#[derive(Clone)]
pub struct MovedSkin {
    drift: wgpu::TextureView,
    press: wgpu::TextureView,
}

impl MovedSkin {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, field: &Field) -> Self {
        Self {
            drift: drift_texture(device, queue, field),
            press: press_texture(device, queue, field),
        }
    }

    /// For a creature whose skin is where the bones have it.
    pub(crate) fn none(device: &wgpu::Device) -> Self {
        Self {
            drift: no_drift(device),
            press: device
                .create_texture(&flat([1; 2]))
                .create_view(&Default::default()),
        }
    }

    pub(crate) fn is_needed(field: &Field) -> bool {
        field.drift().is_some() || field.press().is_some()
    }

    /// With the numbers of their bindings in `field.wgsl`.
    pub fn views(&self) -> [(u32, &wgpu::TextureView); 2] {
        [(15, &self.drift), (17, &self.press)]
    }

    /// Whether it is flat or has depth, by the number of its binding.
    pub(crate) fn dimension(binding: u32) -> wgpu::TextureViewDimension {
        match binding {
            17 => wgpu::TextureViewDimension::D2,
            _ => wgpu::TextureViewDimension::D3,
        }
    }
}

/// `press` in `field.wgsl`.
fn press_texture(device: &wgpu::Device, queue: &wgpu::Queue, field: &Field) -> wgpu::TextureView {
    let (size, texels) = field
        .press()
        .map_or(([1; 2], vec![[0.0; 4]]), |press| press.rows());
    let texture = device.create_texture_with_data(
        queue,
        &flat(size),
        TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(&texels),
    );
    texture.create_view(&Default::default())
}

fn flat([width, height]: [usize; 2]) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("press"),
        dimension: wgpu::TextureDimension::D2,
        ..descriptor([width, height, 1])
    }
}

/// `drift` in `field.wgsl`.
fn drift_texture(device: &wgpu::Device, queue: &wgpu::Queue, field: &Field) -> wgpu::TextureView {
    let (size, texels) = field.drift().map_or(([1; 3], vec![[0.0; 4]]), |drift| {
        let (low, side, [nx, ny, nz]) = drift.grid();
        // A layer for the numbers that go with the grid, and then the grid.
        let mut texels = vec![[0.0f32; 4]; nx * ny];
        texels[0] = low.extend(side).into();
        texels[1][0] = drift.slope();
        texels.extend(
            drift
                .corners()
                .iter()
                .map(|corner| <[f32; 4]>::from(corner.extend(0.0))),
        );
        ([nx, ny, nz + 1], texels)
    });
    crate::renderer::send(16 * texels.len());
    let texture = device.create_texture_with_data(
        queue,
        &descriptor(size),
        TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(&texels),
    );
    texture.create_view(&Default::default())
}

fn descriptor(size: [usize; 3]) -> wgpu::TextureDescriptor<'static> {
    let [width, height, depth_or_array_layers] = size.map(|n| n as u32);
    wgpu::TextureDescriptor {
        label: Some("drift"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    }
}

/// The same for a creature whose skin is where the bones have it. It has only the first layer,
/// and nobody reads that.
fn no_drift(device: &wgpu::Device) -> wgpu::TextureView {
    let texture = device.create_texture(&descriptor([1; 3]));
    texture.create_view(&Default::default())
}

/// How much steeper distances to the skin get at most where it has moved.
pub(crate) fn steep(field: &Field) -> f32 {
    1.0 + field.moved_slope()
}

/// The same without what the floor does.
pub(crate) fn steep_unpressed(field: &Field) -> f32 {
    1.0 + field.drift().map_or(0.0, |drift| drift.slope())
}

/// Where the skin was the last time that each place was drawn.
#[derive(Default)]
pub(crate) struct Drawn {
    low: Vec3,
    side: f32,
    counts: [usize; 3],
    /// How far it had moved at each of the places.
    held: Vec<Vec3>,
    /// What was pressed by the floor.
    press: Option<Arc<Press>>,
    /// How often only what differs from that was drawn again.
    skips: usize,
}

impl Drawn {
    /// Catches up with the skin, and returns where it moved as spheres. `None` if that can be
    /// anywhere.
    pub fn update(&mut self, field: &Field) -> Option<Vec<(Vec3, f32)>> {
        let before = std::mem::take(&mut self.press);
        let now = field.press();
        let mut pressed = Vec::new();
        if before.is_some() || now.is_some() {
            let (low, high) = field.bounding_box();
            let still = 0.25 * STILL * (high - low).max_element();
            // What is skipped would add up little by little.
            self.skips = (self.skips + 1) % MOST_SKIPS;
            let is_exact = self.skips == 0;
            for (one, other) in [(before.as_ref(), now), (now, before.as_ref())] {
                let other = other.filter(|_| !is_exact).map(|press| &**press);
                pressed.extend(one.into_iter().flat_map(|press| press.reach(other, still)));
            }
        }
        self.press = now.cloned();
        let mut moved = self.follow(field)?;
        moved.extend(pressed);
        Some(moved)
    }

    fn follow(&mut self, field: &Field) -> Option<Vec<(Vec3, f32)>> {
        let drift = field.drift().map(|drift| &**drift);
        if drift.is_none() && self.held.is_empty() {
            return Some(Vec::new());
        }
        let (low, high) = field.bounding_box();
        let [nx, ny, nz] = self.counts;
        let end = self.low + Vec3::new(nx as f32, ny as f32, nz as f32) * self.side;
        let mut is_new = false;
        if self.held.is_empty() || low.cmplt(self.low).any() || high.cmpgt(end).any() {
            let room = 0.1 * (high - low).max_element();
            self.low = low - room;
            let size = high - low + 2.0 * room;
            self.side = size.max_element() / SPOTS;
            self.counts = (size / self.side).ceil().to_array().map(|n| n as usize);
            is_new = !self.held.is_empty();
            self.held = vec![Vec3::ZERO; self.counts.iter().product()];
        }
        let still = STILL * SPOTS * self.side;
        let [nx, ny, _] = self.counts;
        let mut moved = Vec::new();
        for (i, held) in self.held.iter_mut().enumerate() {
            let at = [i % nx, i / nx % ny, i / (nx * ny)].map(|n| n as f32 + 0.5);
            let spot = self.low + Vec3::from(at) * self.side;
            let away = drift.map_or(Vec3::ZERO, |drift| Drift::at(drift, spot));
            if held.distance_squared(away) > still * still || (drift.is_none() && *held != away) {
                *held = away;
                // To its corners.
                moved.push((spot, 0.87 * self.side));
            }
        }
        if drift.is_none() {
            self.held.clear();
        }
        (!is_new).then_some(moved)
    }
}
