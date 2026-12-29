//! The creature as an ordinary GPUI picture. wgpu draws it out of sight, and it is
//! copied to memory and from there to GPUI.
//!
//! It only takes what GPUI has published, so it works wherever GPUI does. Its price is
//! the copying, which grows with the number of pixels.

use std::{
    collections::VecDeque,
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use flesh_viewport::{Frame, Gpu, Studio};
use gpui::{Bounds, Corners, Pixels, RenderImage, Window};

use crate::view::{Engine, Want};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;

/// How many pictures can be on their way at once. More would only show later.
const ABREAST: usize = 2;

pub struct Copied {
    pub engine: Engine,
    canvas: Option<(wgpu::Texture, wgpu::TextureView)>,
    on_the_way: VecDeque<Copy>,
    /// What was drawn last.
    drawn: Option<Want>,
    image: Option<Arc<RenderImage>>,
}

/// A picture on its way to memory.
struct Copy {
    buffer: wgpu::Buffer,
    size: [u32; 2],
    has_landed: Arc<AtomicBool>,
}

impl Copied {
    /// Takes a while. See [`Engine::warm_up`].
    pub fn engine() -> Result<Engine, Box<dyn Error>> {
        let gpu = Gpu::open(&wgpu::Instance::default(), None)?;
        Engine::warm_up(gpu, FORMAT)
    }

    pub fn new(engine: Engine) -> Self {
        Self {
            engine,
            canvas: None,
            on_the_way: VecDeque::new(),
            drawn: None,
            image: None,
        }
    }

    /// Catches up with a creature that has changed.
    pub fn load(&mut self, studio: &Studio) {
        self.engine.load(studio);
        self.forget();
    }

    /// Draws the next one, even if it is the same.
    pub fn forget(&mut self) {
        self.drawn = None;
    }

    /// How many of the pixels along each side to draw while something moves.
    pub fn share(&self) -> f32 {
        self.engine.share()
    }

    /// Shows the latest picture that has arrived, and draws the next one if the creature
    /// would look different on it. Returns whether to call it again soon, because this one does
    /// not show yet.
    pub fn draw(
        &mut self,
        want: Want,
        area: Bounds<Pixels>,
        window: &mut Window,
    ) -> Result<bool, Box<dyn Error>> {
        if self.engine.gpu.is_lost() {
            return Err(flesh_viewport::LOST.into());
        }
        self.engine.gpu.device.poll(wgpu::PollType::Poll)?;
        while let Some(copy) = self
            .on_the_way
            .pop_front_if(|copy| copy.has_landed.load(Ordering::Acquire))
        {
            let image = Arc::new(copy.read()?);
            if let Some(old) = self.image.replace(image) {
                window.drop_image(old)?;
            }
        }
        let has_room = want.frame().size.iter().all(|side| *side > 0);
        if let Some(want) = want.after(self.drawn).filter(|_| has_room)
            && self.on_the_way.len() < ABREAST
            && !self.engine.gpu.is_busy()
        {
            match want {
                Want::Soon(_, share) => {
                    self.send_soon(want.frame(), share);
                    self.drawn = Some(want);
                }
                Want::Sharp(frame) => {
                    if let Some(sharp) = self.engine.sharpen(&frame).cloned() {
                        self.send(&sharp, frame);
                        self.drawn = Some(want);
                    }
                }
            }
        }
        if let Some(image) = &self.image {
            window.paint_image(area, area, Corners::default(), image.clone(), 0, false)?;
        }
        Ok(!self.on_the_way.is_empty() || want.after(self.drawn).is_some())
    }

    fn send_soon(&mut self, frame: Frame, share: f32) {
        let device = &self.engine.gpu.device;
        let [width, height] = frame.size;
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let (canvas, view) = match self.canvas.take() {
            Some(canvas) if canvas.0.size() == extent => canvas,
            _ => {
                let canvas = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("canvas"),
                    size: extent,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let view = canvas.create_view(&Default::default());
                (canvas, view)
            }
        };
        self.engine.draw(&view, &frame, share);
        self.send(&canvas, frame);
        self.canvas = Some((canvas, view));
    }

    /// Has this picture of the frame copied to memory.
    fn send(&mut self, picture: &wgpu::Texture, frame: Frame) {
        let gpu = &self.engine.gpu;
        let device = &gpu.device;
        let [width, height] = frame.size;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("copy"),
            size: u64::from(padded_row(width)) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            picture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row(width)),
                    rows_per_image: None,
                },
            },
            picture.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        let has_landed = Arc::new(AtomicBool::new(false));
        let landed = has_landed.clone();
        buffer.map_async(wgpu::MapMode::Read, .., move |_| {
            landed.store(true, Ordering::Release);
        });
        self.on_the_way.push_back(Copy {
            buffer,
            size: frame.size,
            has_landed,
        });
    }
}

impl Copy {
    fn read(&self) -> Result<RenderImage, Box<dyn Error>> {
        let [width, height] = self.size;
        let mapped = self.buffer.get_mapped_range(..)?;
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for line in mapped.chunks(padded_row(width) as usize) {
            pixels.extend_from_slice(&line[..width as usize * 4]);
        }
        // Blue comes first, whatever the type says. That is how GPUI wants it.
        let pixels = image::RgbaImage::from_raw(width, height, pixels)
            .ok_or("the picture came back in the wrong size")?;
        Ok(RenderImage::new(vec![image::Frame::new(pixels)]))
    }
}

fn padded_row(width: u32) -> u32 {
    (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}
