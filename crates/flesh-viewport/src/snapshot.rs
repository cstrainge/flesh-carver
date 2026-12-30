use std::{error::Error, fs, path::Path};

use crate::{Frame, Gpu, LOST, Lock, Renderer, Studio};

/// How [`pixels`] are stored.
pub const SNAPSHOT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Renders one image to a PNG without opening a window, with these `locks` on the creature if
/// there are any, and its own if not.
pub fn snapshot(
    gpu: &Gpu,
    studio: &Studio,
    frame: &Frame,
    locks: &[Lock],
    path: &Path,
) -> Result<(), Box<dyn Error>> {
    let mut renderer = Renderer::for_pictures(gpu, studio);
    if !locks.is_empty() {
        renderer.set_hair(gpu, studio, locks);
    }
    let pixels = pixels(gpu, &renderer, frame)?;
    fs::write(path, png(frame.size, &pixels)?)?;
    Ok(())
}

/// Packs an image of [`pixels`] into a PNG.
pub fn png(size: [u32; 2], pixels: &[u8]) -> Result<Vec<u8>, png::EncodingError> {
    png_with(size, pixels, &[])
}

/// The same with notes in it, each under a name. They come before the image, so they can be
/// read without unpacking that.
pub fn png_with(
    [width, height]: [u32; 2],
    pixels: &[u8],
    notes: &[(&str, &str)],
) -> Result<Vec<u8>, png::EncodingError> {
    let mut packed = Vec::new();
    let mut encoder = png::Encoder::new(&mut packed, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    for (name, note) in notes {
        encoder.add_text_chunk((*name).to_owned(), (*note).to_owned())?;
    }
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(packed)
}

/// Red, green, blue and alpha of each pixel of an image, row by row. The renderer has to be
/// one for [`SNAPSHOT`].
pub fn pixels(gpu: &Gpu, renderer: &Renderer, frame: &Frame) -> Result<Vec<u8>, Box<dyn Error>> {
    let [width, height] = frame.size;
    let limit = gpu.device.limits().max_texture_dimension_2d;
    if width == 0 || height == 0 || width > limit || height > limit {
        return Err(format!("image sides must be between 1 and {limit} pixels").into());
    }
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("snapshot"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SNAPSHOT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    renderer.draw(gpu, &texture.create_view(&Default::default()), frame);
    if gpu.is_lost() {
        return Err(LOST.into());
    }

    let row = width * 4;
    let padded_row = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("snapshot"),
        size: u64::from(padded_row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: None,
            },
        },
        size,
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.map_async(wgpu::MapMode::Read, .., |_| {});
    gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
    let mapped = buffer.get_mapped_range(..)?;
    Ok(mapped
        .chunks(padded_row as usize)
        .flat_map(|line| &line[..row as usize])
        .copied()
        .collect())
}

/// Writes one of many images to a PNG. The renderer has to be one for [`SNAPSHOT`], and only
/// has to be made once.
pub fn save_image(
    gpu: &Gpu,
    renderer: &Renderer,
    frame: &Frame,
    path: &Path,
) -> Result<(), Box<dyn Error>> {
    let pixels = pixels(gpu, renderer, frame)?;
    fs::write(path, png(frame.size, &pixels)?)?;
    Ok(())
}
