//! The view that wgpu draws the creature in. GPUI puts it under its own content.

use std::{error::Error, ptr::NonNull};

use flesh_viewport::{Gpu, Studio};
use gpui::{App, NativeView, Window};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::NSView;
use objc2_quartz_core::CAMetalLayer;
use wgpu::{CurrentSurfaceTexture, SurfaceTargetUnsafe};

use crate::view::{Canvas, Engine, Want};

/// The place for the creature in the window, before there is anything to draw it with.
pub struct Place {
    element: NativeView,
    layer: Retained<CAMetalLayer>,
}

pub struct Live {
    /// The element that shows the creature.
    pub element: NativeView,
    layer: Retained<CAMetalLayer>,
    screen: Screen,
    pub engine: Engine,
    /// Where images are drawn before they go on the screen.
    canvas: Option<Canvas>,
    /// What is on the screen now.
    shown: Option<Want>,
}

/// What the graphics device draws on.
pub struct Screen {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

impl Place {
    /// Returns what [`engine`] needs too, which does not have to stay on this thread.
    pub fn new(
        window: &mut Window,
        cx: &mut App,
    ) -> Result<(Self, wgpu::Instance, wgpu::Surface<'static>), Box<dyn Error>> {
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
        Ok((Self { element, layer }, instance, surface))
    }
}

/// Takes a while. See [`Engine::warm_up`].
pub fn engine(
    instance: &wgpu::Instance,
    surface: wgpu::Surface<'static>,
) -> Result<(Engine, Screen), Box<dyn Error>> {
    let gpu = Gpu::open(instance, Some(&surface))?;
    let mut config = surface
        .get_default_config(&gpu.adapter, 1, 1)
        .ok_or("this graphics device cannot draw to the window")?;
    // The renderer outputs linear color.
    config.format = config.format.add_srgb_suffix();
    // Sharp images are drawn elsewhere and copied to it.
    // Every image that waits for the screen is one more that the hand is ahead of it.
    config.desired_maximum_frame_latency = 1;
    config.usage |= wgpu::TextureUsages::COPY_DST;
    let engine = Engine::warm_up(gpu, config.format)?;
    Ok((engine, Screen { surface, config }))
}

impl Live {
    pub fn new(place: Place, engine: Engine, screen: Screen) -> Self {
        Self {
            element: place.element,
            layer: place.layer,
            screen,
            canvas: None,
            engine,
            shown: None,
        }
    }

    /// Catches up with a creature that has changed.
    pub fn load(&mut self, studio: &Studio) {
        self.engine.load(studio);
        self.forget();
    }

    /// Draws the next one, even if it is the same.
    pub fn forget(&mut self) {
        self.shown = None;
    }

    /// How many of the pixels along each side to draw while something moves.
    pub fn share(&self) -> f32 {
        self.engine.share()
    }

    /// Draws the creature, if it would look different from last time. Returns whether to try
    /// again soon. `scale` is that of the display.
    pub fn draw(&mut self, want: Want, scale: f32) -> Result<bool, Box<dyn Error>> {
        if self.engine.gpu.is_lost() {
            return Err(flesh_viewport::LOST.into());
        }
        let Some(want) = want.after(self.shown) else {
            return Ok(false);
        };
        if self.engine.gpu.is_busy() {
            return Ok(true);
        }
        let frame = want.frame();
        let [width, height] = frame.size;
        if width == 0 || height == 0 {
            return Ok(false);
        }
        // Before anything is asked of the surface, which goes on showing the last image until
        // all of this one is there.
        let share = match want {
            Want::Soon(_, share) => share,
            Want::Sharp(_) => 1.0,
        };
        let image = match want {
            Want::Soon(..) => {
                let (image, view) = self.engine.canvas(frame.size, self.canvas.take());
                self.engine.draw(&view, &frame, share);
                self.canvas.insert((image, view)).0.clone()
            }
            Want::Sharp(_) => match self.engine.sharpen(&frame) {
                Some(image) => image.clone(),
                None => return Ok(true),
            },
        };
        if self.engine.gpu.is_lost() {
            return Err(flesh_viewport::LOST.into());
        }
        let Screen { surface, config } = &mut self.screen;
        let engine = &self.engine;
        if [config.width, config.height] != frame.size {
            (config.width, config.height) = (width, height);
            self.layer.setContentsScale((scale * share).into());
            surface.configure(&engine.gpu.device, config);
        }
        let target = match surface.get_current_texture() {
            CurrentSurfaceTexture::Success(image) | CurrentSurfaceTexture::Suboptimal(image) => {
                image
            }
            CurrentSurfaceTexture::Outdated => {
                surface.configure(&engine.gpu.device, config);
                return Ok(true);
            }
            CurrentSurfaceTexture::Timeout => return Ok(true),
            // GPUI draws again when the window shows again.
            CurrentSurfaceTexture::Occluded => return Ok(false),
            CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Validation => {
                return Err("the view's surface was rejected".into());
            }
        };
        let mut encoder = engine
            .gpu
            .device
            .create_command_encoder(&Default::default());
        let [from, to] = [&image, &target.texture].map(wgpu::Texture::as_image_copy);
        encoder.copy_texture_to_texture(from, to, image.size());
        engine.gpu.queue.submit([encoder.finish()]);
        engine.gpu.queue.present(target);
        self.shown = Some(want);
        Ok(false)
    }
}
