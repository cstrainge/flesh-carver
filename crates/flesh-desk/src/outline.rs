//! The small outline of the whole creature, which stays in sight during close work.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use flesh_viewport::{Gpu, OrbitCamera, Renderer, colors::BONE};
use gpui::RenderImage;

/// How many pixels it has along each side.
const SIDE: u32 = 256;
/// wgpu wants rows to be a multiple of 256 bytes long, which these are.
const BYTES: u64 = (SIDE * SIDE * 4) as u64;
/// It does not have to be as quick as the creature itself, which gets the time instead.
const PAUSE: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Outline {
    canvas: Option<wgpu::Texture>,
    on_the_way: Option<(wgpu::Buffer, Arc<AtomicBool>)>,
    /// What was drawn last, and when.
    drawn: Option<(OrbitCamera, Instant)>,
    /// Whether the creature is another one since then.
    is_old: bool,
    pub image: Option<Arc<RenderImage>>,
}

impl Outline {
    pub fn load(&mut self) {
        self.is_old = true;
    }

    /// Whether it is time to draw it from there, or when it will be.
    pub fn wants(&self, camera: OrbitCamera, now: Instant) -> Result<(), Option<Instant>> {
        if self.on_the_way.is_some() {
            return Err(Some(now));
        }
        match self.drawn {
            Some((last, _)) if last == camera && !self.is_old => Err(None),
            Some((_, at)) if now < at + PAUSE => Err(Some(at + PAUSE)),
            _ => Ok(()),
        }
    }

    pub fn draw(&mut self, gpu: &Gpu, creature: &Renderer, camera: OrbitCamera, now: Instant) {
        let format = creature.format();
        let canvas = self.canvas.get_or_insert_with(|| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("outline"),
                size: wgpu::Extent3d {
                    width: SIDE,
                    height: SIDE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        let view = canvas.create_view(&Default::default());
        creature.draw_outline(gpu, &view, camera, SIDE);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("outline"),
            size: BYTES,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            canvas.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIDE * 4),
                    rows_per_image: None,
                },
            },
            canvas.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        let has_landed = Arc::new(AtomicBool::new(false));
        let landed = has_landed.clone();
        buffer.map_async(wgpu::MapMode::Read, .., move |done| {
            landed.store(done.is_ok(), Ordering::Release);
        });
        self.on_the_way = Some((buffer, has_landed));
        self.drawn = Some((camera, now));
        self.is_old = false;
    }

    /// Takes the image that has arrived, if one has, and returns the one before it.
    pub fn catch(&mut self, gpu: &Gpu) -> Option<Arc<RenderImage>> {
        // If the card is lost, the creature itself will say so.
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        let (buffer, _) = self
            .on_the_way
            .take_if(|(_, has_landed)| has_landed.load(Ordering::Acquire))?;
        let covers = buffer.get_mapped_range(..).ok()?;
        let [red, green, blue] = BONE.rgb;
        // Blue comes first, whatever the type says. That is how GPUI wants it.
        let pixels = covers
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [blue, green, red, pixel[3]])
            .collect();
        let pixels = image::RgbaImage::from_raw(SIDE, SIDE, pixels)?;
        let image = RenderImage::new(vec![image::Frame::new(pixels)]);
        self.image.replace(Arc::new(image))
    }
}
