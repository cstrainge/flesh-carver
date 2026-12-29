//! Pictures for the marks in a recording.

use crate::{Gpu, trip::Shutter};

/// A small picture of the window, for a mark in a recording.
pub struct Small {
    pub size: [u32; 2],
    texture: wgpu::Texture,
    buffer: wgpu::Buffer,
    /// How many bytes a row takes in the buffer.
    row: u32,
}

impl Small {
    pub fn new(gpu: &Gpu, size: [u32; 2], format: wgpu::TextureFormat) -> Self {
        let [width, height] = size;
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            size,
            texture,
            buffer,
            row,
        }
    }

    pub fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&Default::default())
    }

    /// Where to draw it.
    pub fn pass<'a>(&self, encoder: &'a mut wgpu::CommandEncoder) -> wgpu::RenderPass<'a> {
        let view = self.view();
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("picture"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        })
    }

    /// Has to be in the same encoder, after all that is drawn.
    pub fn copy(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.row),
                    rows_per_image: None,
                },
            },
            self.texture.size(),
        );
    }

    /// Hands it over once the graphics card is done, without waiting for that.
    pub fn develop(self, gpu: &Gpu, shutter: Shutter) {
        let device = gpu.device.clone();
        std::thread::spawn(move || {
            let size = self.size;
            let Some(mut pixels) = self.read(&device) else {
                return;
            };
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel[3] = u8::MAX;
            }
            shutter.keep(size, &pixels);
        });
    }

    /// Red, green, blue and alpha of each pixel, once the graphics card is done. This waits for
    /// that. None on a rare screen that has something else.
    pub(crate) fn read(self, device: &wgpu::Device) -> Option<Vec<u8>> {
        let is_blue_first = match self.texture.format().remove_srgb_suffix() {
            wgpu::TextureFormat::Bgra8Unorm => true,
            wgpu::TextureFormat::Rgba8Unorm => false,
            _ => return None,
        };
        self.buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let mapped = self.buffer.get_mapped_range(..).ok()?;
        let rows = mapped.chunks(self.row as usize);
        let mut pixels: Vec<u8> = rows
            .flat_map(|row| &row[..4 * self.size[0] as usize])
            .copied()
            .collect();
        if is_blue_first {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        Some(pixels)
    }
}
