//! The window and everything needed to draw into it.

use std::{
    error::Error,
    sync::Arc,
    time::{Duration, Instant},
};

use flesh_viewport::{Coming, Frame, Gpu, Pace, Renderer, Studio, Tool, trip::Shutter};
use wgpu::CurrentSurfaceTexture;
use winit::{
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{Window, WindowAttributes},
};

use crate::icon;

/// The creature is drawn here, and only when it looks different from last time, so
/// that moving the pointer over a button does not draw it again.
const SCENE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Something that has changed again within this time is moving. Once nothing has for as long,
/// the creature is drawn sharp.
const REST: Duration = Duration::from_millis(60);
/// How long to go on with the sharp image before looking whether the hand has moved again.
const SPELL: Duration = Duration::from_millis(10);

/// How often to look whether hair can be drawn.
const HAIR_CHECK: Duration = Duration::from_millis(100);

pub struct Screen {
    pub window: Arc<Window>,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    /// None until the card is ready for it.
    creature: Option<Renderer>,
    /// None once that draws as well as it can.
    coming: Option<Coming>,
    scene: Scene,
    input: egui_winit::State,
    panels: egui_wgpu::Renderer,
}

struct Scene {
    /// What to draw while it moves. It may only use a part of this.
    soft: Image,
    sharp: Image,
    /// What is on the soft image, or on both.
    shown: Option<Frame>,
    /// How many of the pixels along each side of the soft image are in use.
    share: f32,
    /// How many rows of the sharp image are done.
    rows: u32,
    is_sharp: bool,
    changed_at: Option<Instant>,
    pace: Pace,
}

struct Image {
    view: wgpu::TextureView,
    id: egui::TextureId,
}

impl Screen {
    pub fn open(events: &ActiveEventLoop, context: &egui::Context) -> Result<Self, Box<dyn Error>> {
        // Scaled up, as laptops and Windows do, even a big screen has few points. A window
        // taller than the screen would have its lower tools below the edge.
        let room = events
            .primary_monitor()
            .or_else(|| events.available_monitors().next())
            .map(|monitor| monitor.size().to_logical::<f64>(monitor.scale_factor()));
        // Less what a title, a menu and a task bar take.
        let room = room.map_or([f64::MAX; 2], |size| {
            [size.width - 40.0, size.height - 120.0]
        });
        let is_tight = room[0] < 1280.0 || room[1] < 800.0;
        let size = LogicalSize::new(1280.0_f64.min(room[0]), 800.0_f64.min(room[1]));
        let attributes = WindowAttributes::default()
            .with_title("Flesh Carver")
            .with_min_inner_size(LogicalSize::new(820, 560))
            .with_inner_size(size)
            .with_maximized(is_tight);
        let attributes = icon::on(attributes);
        let window = Arc::new(events.create_window(attributes)?);
        Self::on(window, events, context)
    }

    /// Whether the graphics card has given up. Nothing shows any more then, and only another
    /// screen on the same window helps.
    pub fn is_lost(&self) -> bool {
        self.gpu.is_lost()
    }

    /// Whether to leave everything as it is for now. See [`Gpu::is_busy`].
    pub fn is_busy(&self) -> bool {
        self.gpu.is_busy()
    }

    /// Draws to this window from now on. The panels must be new to `context`.
    pub fn on(
        window: Arc<Window>,
        events: &ActiveEventLoop,
        context: &egui::Context,
    ) -> Result<Self, Box<dyn Error>> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(events.owned_display_handle()),
        ));
        let surface = instance.create_surface(window.clone())?;
        let gpu = Gpu::open(&instance, Some(&surface))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("this graphics device cannot draw to the window")?;
        // The panels blend their colors the way screens store them.
        let format = config.format.remove_srgb_suffix();
        if format != config.format {
            config.view_formats.push(format);
        }
        // Every image that waits for the screen is one more that the hand is ahead of it.
        config.desired_maximum_frame_latency = 1;
        surface.configure(&gpu.device, &config);
        let waker = window.clone();
        let coming = Coming::new(&gpu, SCENE, move || waker.request_redraw());
        let mut panels = egui_wgpu::Renderer::new(&gpu.device, format, Default::default());
        let [soft, sharp] = [wgpu::FilterMode::Linear, wgpu::FilterMode::Nearest].map(|filter| {
            let view = scene_view(&gpu, &config);
            let id = panels.register_native_texture(&gpu.device, &stored(&view), filter);
            Image { view, id }
        });
        let pace = Pace::new(&gpu.device, &gpu.queue);
        let input = egui_winit::State::new(
            context.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        Ok(Self {
            window,
            instance,
            surface,
            config,
            gpu,
            creature: None,
            coming: Some(coming),
            scene: Scene {
                soft,
                sharp,
                shown: None,
                share: 1.0,
                rows: 0,
                is_sharp: false,
                changed_at: None,
                pace,
            },
            input,
            panels,
        })
    }

    /// Width and height in pixels.
    pub fn size(&self) -> [u32; 2] {
        [self.config.width, self.config.height]
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        // Minimized windows report zero, which a surface cannot have.
        if width == 0 || height == 0 || self.size() == [width, height] {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.gpu.device, &self.config);
        self.scene.shown = None;
        for (image, filter) in [
            (&mut self.scene.soft, wgpu::FilterMode::Linear),
            (&mut self.scene.sharp, wgpu::FilterMode::Nearest),
        ] {
            image.view = scene_view(&self.gpu, &self.config);
            self.panels.update_egui_texture_from_wgpu_texture(
                &self.gpu.device,
                &stored(&image.view),
                filter,
                image.id,
            );
        }
    }

    /// Takes over what the card has got ready since. Call it before each [`draw`](Self::draw).
    pub fn get_ready(&mut self, studio: &Studio) -> Result<(), Box<dyn Error>> {
        let Some(coming) = &self.coming else {
            return Ok(());
        };
        if self.creature.is_none() {
            self.creature = coming.start(&self.gpu, studio)?;
            self.scene.shown = None;
        }
        if let Some(creature) = &mut self.creature
            && coming.improve(creature)?
        {
            self.coming = None;
            // What it learned from the rough ones would be too much to ask for.
            self.scene.pace = Pace::new(&self.gpu.device, &self.gpu.queue);
            self.scene.shown = None;
        }
        Ok(())
    }

    /// Catches up with a creature that has changed.
    pub fn load(&mut self, studio: &Studio) {
        if let Some(creature) = &mut self.creature {
            creature.load(&self.gpu, studio);
        }
        self.scene.shown = None;
    }

    /// Whether hair can be drawn now that could not before, once the creature is loaded again.
    pub fn has_hair_come(&self) -> bool {
        let creature = self.creature.as_ref();
        creature.is_some_and(Renderer::has_hair_come)
    }

    /// Lets the panels know what happened.
    pub fn tell_panels(&mut self, event: &WindowEvent) {
        let _ = self.input.on_window_event(&self.window, event);
    }

    /// Lays out the panels. Draw what comes out with [`draw`](Self::draw).
    pub fn lay_out(&mut self, mut show: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
        let input = self.input.take_egui_input(&self.window);
        let news = match (&self.coming, &self.creature) {
            (None, _) => None,
            (_, None) => Some("Getting ready to draw. The first time takes a few seconds."),
            (_, Some(_)) => Some("Still rough. The details are on their way."),
        };
        self.input.egui_ctx().clone().run_ui(input, |ui| {
            show(ui);
            if let Some(news) = news {
                tell(ui.ctx(), news);
            }
        })
    }

    /// Draws the creature with the panels over it. Returns when to draw again, if the
    /// panels are in the middle of something or the creature is not sharp yet. `is_still` is
    /// false while something moves for sure. `shutter` gets a small picture of all of it.
    pub fn draw(
        &mut self,
        mut frame: Frame,
        output: egui::FullOutput,
        is_still: bool,
        shutter: Option<Shutter>,
    ) -> Result<Option<Instant>, Box<dyn Error>> {
        self.input
            .handle_platform_output(&self.window, output.platform_output);
        let gpu = &self.gpu;
        // These only come once, so they cannot wait for a surface.
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                self.panels
                    .update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let delays = output.viewport_output.values().map(|v| v.repaint_delay);
        let again = delays
            .min()
            .and_then(|delay| Instant::now().checked_add(delay));
        let mut again = again.filter(|at| *at < Instant::now() + Duration::from_secs(3600));

        let image = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(image) | CurrentSurfaceTexture::Suboptimal(image) => {
                image
            }
            CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return Ok(again);
            }
            CurrentSurfaceTexture::Lost => {
                self.surface = self.instance.create_surface(self.window.clone())?;
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return Ok(again);
            }
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return Ok(again);
            }
            // The system asks for a redraw when the window shows again.
            CurrentSurfaceTexture::Occluded => return Ok(None),
            CurrentSurfaceTexture::Validation => {
                return Err("the window surface was rejected".into());
            }
        };

        if let Some(creature) = &mut self.creature {
            if frame.tool == Tool::Hair {
                creature.expect_hair(gpu);
            }
            if creature.waits_for_hair() {
                let soon = Instant::now() + HAIR_CHECK;
                again = Some(again.map_or(soon, |again| again.min(soon)));
            }
        }
        frame.size = self.size();
        let scene = &mut self.scene;
        let now = Instant::now();
        let mut sharpen_at = scene.changed_at.map_or(now, |at| at + REST);
        if let Some(creature) = &self.creature
            && scene.shown != Some(frame)
        {
            let is_moving = !is_still || now < sharpen_at;
            let share = scene.pace.share();
            let part = Frame {
                size: frame.size.map(|side| soft_side(side, share)),
                ..frame
            };
            creature.draw_at(gpu, &scene.soft.view, &part, &mut scene.pace, share);
            scene.shown = Some(frame);
            scene.share = share;
            scene.rows = 0;
            scene.is_sharp = false;
            scene.changed_at = Some(now);
            sharpen_at = if is_moving { now + REST } else { now };
        } else if let Some(creature) = &self.creature
            && scene.share < 1.0
            && !scene.is_sharp
            && now >= sharpen_at
        {
            let until = Some(now + SPELL);
            let (view, rows) = (&scene.sharp.view, &mut scene.rows);
            scene.is_sharp = creature.draw_until(gpu, view, &frame, rows, until);
        }
        if self.creature.is_some() && scene.share < 1.0 && !scene.is_sharp {
            again = Some(again.map_or(sharpen_at, |at| at.min(sharpen_at)));
        }

        let scale = output.pixels_per_point;
        let size = egui::vec2(frame.size[0] as f32, frame.size[1] as f32) / scale;
        // Only the part that was drawn, and not half a pixel further.
        let mut used = egui::pos2(1.0, 1.0);
        let mut image_id = self.scene.sharp.id;
        if !self.scene.is_sharp {
            let gap = if self.scene.share < 1.0 { 0.5 } else { 0.0 };
            let [x, y] = frame
                .size
                .map(|side| (soft_side(side, self.scene.share) as f32 - gap) / side as f32);
            used = egui::pos2(x, y);
            image_id = self.scene.soft.id;
        }
        let mut scene = egui::Mesh::with_texture(image_id);
        scene.add_rect_with_uv(
            egui::Rect::from_min_size(egui::Pos2::ZERO, size),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), used),
            egui::Color32::WHITE,
        );
        let mut shapes = output.shapes;
        shapes.insert(
            0,
            egui::epaint::ClippedShape {
                clip_rect: egui::Rect::EVERYTHING,
                shape: scene.into(),
                transform_after_tessellation: Default::default(),
            },
        );
        let pieces = self.input.egui_ctx().tessellate(shapes, scale);
        let area = egui_wgpu::ScreenDescriptor {
            size_in_pixels: frame.size,
            pixels_per_point: scale,
        };
        let view_format = self.config.format.remove_srgb_suffix();
        let view = image.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(view_format),
            ..Default::default()
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let extra =
            self.panels
                .update_buffers(&gpu.device, &gpu.queue, &mut encoder, &pieces, &area);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("panels"),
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
            });
            self.panels
                .render(&mut pass.forget_lifetime(), &pieces, &area);
        }
        let small = shutter.map(|shutter| {
            let scale = (Shutter::WIDTH as f32 / frame.size[0] as f32).min(1.0);
            let small = Small::new(
                gpu,
                frame.size.map(|side| soft_side(side, scale)),
                view_format,
            );
            // The panels are laid out in points, so fewer pixels for each make them smaller.
            let area = egui_wgpu::ScreenDescriptor {
                size_in_pixels: small.size,
                pixels_per_point: area.pixels_per_point * small.size[0] as f32
                    / frame.size[0] as f32,
            };
            let pass = small.pass(&mut encoder);
            self.panels
                .render(&mut pass.forget_lifetime(), &pieces, &area);
            small.copy(&mut encoder);
            (small, shutter)
        });
        gpu.queue
            .submit(extra.into_iter().chain([encoder.finish()]));
        if let Some((small, shutter)) = small {
            small.develop(gpu, shutter);
        }
        for id in &output.textures_delta.free {
            self.panels.free_texture(id);
        }
        self.window.pre_present_notify();
        gpu.queue.present(image);
        Ok(again)
    }
}

/// Says over the creature what is going on.
fn tell(context: &egui::Context, news: &str) {
    egui::Area::new(egui::Id::unique("news"))
        .anchor(egui::Align2::CENTER_TOP, [0.0, 72.0])
        .interactable(false)
        .show(context, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(news);
                });
            });
        });
}

/// How many pixels to draw for a side of the image that is this long.
fn soft_side(side: u32, share: f32) -> u32 {
    ((side as f32 * share).round() as u32).clamp(1, side)
}

fn scene_view(gpu: &Gpu, config: &wgpu::SurfaceConfiguration) -> wgpu::TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene"),
        size: wgpu::Extent3d {
            width: config.width,
            height: config.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SCENE,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[SCENE.remove_srgb_suffix()],
    });
    texture.create_view(&Default::default())
}

/// The same image with its colors as they are stored, which is what the panels take.
fn stored(view: &wgpu::TextureView) -> wgpu::TextureView {
    view.texture().create_view(&wgpu::TextureViewDescriptor {
        format: Some(SCENE.remove_srgb_suffix()),
        usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
        ..Default::default()
    })
}

/// A small picture of the window, for a mark in a recording.
struct Small {
    size: [u32; 2],
    texture: wgpu::Texture,
    buffer: wgpu::Buffer,
    /// How many bytes a row takes in the buffer.
    row: u32,
}

impl Small {
    fn new(gpu: &Gpu, size: [u32; 2], format: wgpu::TextureFormat) -> Self {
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

    fn pass<'a>(&self, encoder: &'a mut wgpu::CommandEncoder) -> wgpu::RenderPass<'a> {
        let view = self.texture.create_view(&Default::default());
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

    fn copy(&self, encoder: &mut wgpu::CommandEncoder) {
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
    fn develop(self, gpu: &Gpu, shutter: Shutter) {
        let format = self.texture.format();
        let is_blue_first = matches!(format, wgpu::TextureFormat::Bgra8Unorm);
        if !is_blue_first && format != wgpu::TextureFormat::Rgba8Unorm {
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
