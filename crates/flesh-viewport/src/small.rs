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
        let format = self.texture.format();
        let plain = format.remove_srgb_suffix();
        let is_blue_first = plain == wgpu::TextureFormat::Bgra8Unorm;
        if !is_blue_first && plain != wgpu::TextureFormat::Rgba8Unorm {
            // A mark can do without one on a rare screen.
            return;
        }
        let device = gpu.device.clone();
        std::thread::spawn(move || {
            self.buffer.map_async(wgpu::MapMode::Read, .., |_| {});
            if device.poll(wgpu::PollType::wait_indefinitely()).is_err() {
                return;
            }
            let Ok(mapped) = self.buffer.get_mapped_range(..) else {
                return;
            };
            let rows = mapped.chunks(self.row as usize);
            let mut pixels: Vec<u8> = rows
                .flat_map(|row| &row[..4 * self.size[0] as usize])
                .copied()
                .collect();
            for pixel in pixels.as_chunks_mut::<4>().0 {
                if is_blue_first {
                    pixel.swap(0, 2);
                }
                pixel[3] = u8::MAX;
            }
            shutter.keep(self.size, &pixels);
        });
    }
}
