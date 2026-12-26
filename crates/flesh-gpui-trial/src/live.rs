//! The view that wgpu draws the creature in. GPUI puts it under its own content.

use std::{error::Error, ptr::NonNull, time::Instant};

use flesh_viewport::{Frame, Gpu, Renderer, Studio};
use gpui::{App, NativeView, Window};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::NSView;
use objc2_quartz_core::CAMetalLayer;
use wgpu::{CurrentSurfaceTexture, SurfaceTargetUnsafe};

pub struct Live {
    /// The element that shows the creature.
    pub element: NativeView,
    layer: Retained<CAMetalLayer>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    creature: Renderer,
    /// What is on it now.
    shown: Option<Frame>,
}

impl Live {
    pub fn new(studio: &Studio, window: &mut Window, cx: &mut App) -> Result<Self, Box<dyn Error>> {
        let main = MainThreadMarker::new().ok_or("windows belong to the main thread")?;
        let view = NSView::new(main);
        let layer = CAMetalLayer::new();
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        // SAFETY: The view is new, so nothing else holds it, and GPUI retains it.
        let element = unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx)? };

        let instance = wgpu::Instance::default();
        let target = SurfaceTargetUnsafe::CoreAnimationLayer(Retained::as_ptr(&layer) as *mut _);
        // SAFETY: The layer is live, and the surface retains it.
        let surface = unsafe { instance.create_surface_unsafe(target)? };
        let gpu = Gpu::open(&instance, Some(&surface))?;
        let mut config = surface
            .get_default_config(&gpu.adapter, 1, 1)
            .ok_or("this graphics device cannot draw to the window")?;
        // The renderer outputs linear color.
        config.format = config.format.add_srgb_suffix();
        let creature = Renderer::new(&gpu, config.format, studio);
        Ok(Self {
            element,
            layer,
            surface,
            config,
            gpu,
            creature,
            shown: None,
        })
    }

    /// Catches up with a creature that has changed.
    pub fn load(&mut self, studio: &Studio) {
        self.creature.load(&self.gpu, studio);
        self.shown = None;
    }

    /// Draws the creature, if it would look different from last time. Returns whether
    /// it did.
    pub fn draw(&mut self, frame: Frame, scale: f32) -> Result<bool, Box<dyn Error>> {
        let [width, height] = frame.size;
        if width == 0 || height == 0 || self.shown == Some(frame) {
            return Ok(false);
        }
        if [self.config.width, self.config.height] != frame.size {
            (self.config.width, self.config.height) = (width, height);
            self.layer.setContentsScale(scale.into());
            self.surface.configure(&self.gpu.device, &self.config);
        }
        let image = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(image) | CurrentSurfaceTexture::Suboptimal(image) => {
                image
            }
            CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.gpu.device, &self.config);
                return Ok(false);
            }
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => return Ok(false),
            CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Validation => {
                return Err("the view's surface was rejected".into());
            }
        };
        let view = image.texture.create_view(&Default::default());
        self.creature.draw(&self.gpu, &view, &frame);
        self.gpu.queue.present(image);
        self.shown = Some(frame);
        Ok(true)
    }

    /// How long the graphics device takes to draw this by itself, with no window to wait
    /// for. In milliseconds, the median of a few.
    pub fn cost(&self, frame: Frame) -> f32 {
        let [width, height] = frame.size;
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cost"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let mut times: Vec<f32> = (0..30)
            .map(|_| {
                let start = Instant::now();
                self.creature.draw(&self.gpu, &view, &frame);
                let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
                start.elapsed().as_secs_f32() * 1e3
            })
            .collect();
        times.sort_by(f32::total_cmp);
        times[times.len() / 2]
    }
}
