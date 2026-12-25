use std::{error::Error, path::PathBuf, process::ExitCode, sync::Arc};

use flesh_kernel::Field;
use flesh_viewport::{Frame, Gpu, OrbitCamera, Renderer, clawed_arm, snapshot};
use wgpu::CurrentSurfaceTexture;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Window, WindowId},
};

const USAGE: &str = "\
Usage: flesh-viewport [--shot FILE.png] [options]

Opens the viewport, or renders one PNG with --shot.

  --shot FILE      Write an image instead of opening a window
  --size WxH       Image size (default 1600x1000)
  --yaw DEGREES    Camera angle around the creature
  --pitch DEGREES  Camera angle above it
  --zoom FACTOR    2 is twice as close
  --no-bones       Hide the armature lines

In the window: drag to orbit, shift-drag or right-drag to pan, scroll to zoom,
B toggles the bones, R resets the camera, Esc quits.";

struct Options {
    shot: Option<PathBuf>,
    size: [u32; 2],
    camera: OrbitCamera,
    show_bones: bool,
}

impl Options {
    /// Returns `None` when the user asked for help.
    fn parse(
        mut args: impl Iterator<Item = String>,
        mut camera: OrbitCamera,
    ) -> Result<Option<Self>, String> {
        let mut options = Self {
            shot: None,
            size: [1600, 1000],
            camera,
            show_bones: true,
        };
        while let Some(flag) = args.next() {
            let mut value = || args.next().ok_or(format!("{flag} needs a value"));
            let number = |text: String| match text.parse::<f32>() {
                Ok(n) if n.is_finite() => Ok(n),
                _ => Err(format!("{flag} needs a number, not {text:?}")),
            };
            match flag.as_str() {
                "-h" | "--help" => return Ok(None),
                "--shot" => options.shot = Some(value()?.into()),
                "--size" => {
                    let text = value()?;
                    options.size = text
                        .split_once('x')
                        .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
                        .ok_or(format!("--size needs WIDTHxHEIGHT, not {text:?}"))?;
                }
                "--yaw" => camera.yaw = number(value()?)?.to_radians(),
                "--pitch" => camera.pitch = number(value()?)?.clamp(-89.0, 89.0).to_radians(),
                "--zoom" => {
                    let factor = number(value()?)?;
                    if factor <= 0.0 {
                        return Err("--zoom must be above 0".into());
                    }
                    camera.zoom(factor.ln());
                }
                "--no-bones" => options.show_bones = false,
                _ => return Err(format!("unknown option {flag:?}")),
            }
        }
        options.camera = camera;
        Ok(Some(options))
    }
}

fn main() -> ExitCode {
    let field = clawed_arm();
    let camera = OrbitCamera::framing(field.bounding_sphere());
    let options = match Options::parse(std::env::args().skip(1), camera) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(problem) => {
            eprintln!("{problem}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(field, options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("flesh-viewport: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(field: Field, options: Options) -> Result<(), Box<dyn Error>> {
    if let Some(path) = &options.shot {
        let gpu = Gpu::open(&wgpu::Instance::default(), None)?;
        let frame = Frame {
            camera: options.camera,
            size: options.size,
            samples: 3,
            show_bones: options.show_bones,
        };
        return snapshot(&gpu, &field, &frame, path);
    }
    let events = EventLoop::new()?;
    let mut app = App {
        field,
        home: options.camera,
        camera: options.camera,
        show_bones: options.show_bones,
        modifiers: ModifiersState::empty(),
        cursor: PhysicalPosition::default(),
        drag: None,
        screen: None,
        failure: None,
    };
    events.run_app(&mut app)?;
    app.failure.map_or(Ok(()), Err)
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Orbit,
    Pan,
}

struct App {
    field: Field,
    home: OrbitCamera,
    camera: OrbitCamera,
    show_bones: bool,
    modifiers: ModifiersState,
    cursor: PhysicalPosition<f64>,
    /// The button that started the drag, and what it does.
    drag: Option<(MouseButton, Drag)>,
    screen: Option<Screen>,
    failure: Option<Box<dyn Error>>,
}

/// The window and everything needed to draw into it.
struct Screen {
    window: Arc<Window>,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
}

impl Screen {
    fn open(events: &ActiveEventLoop, field: &Field) -> Result<Self, Box<dyn Error>> {
        let attributes = Window::default_attributes()
            .with_title("FleshCarver")
            .with_inner_size(LogicalSize::new(1280, 800));
        let window = Arc::new(events.create_window(attributes)?);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(events.owned_display_handle()),
        ));
        let surface = instance.create_surface(window.clone())?;
        let gpu = Gpu::open(&instance, Some(&surface))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("this graphics device cannot draw to the window")?;
        let format = config.format.add_srgb_suffix();
        if format != config.format {
            config.view_formats.push(format);
        }
        surface.configure(&gpu.device, &config);
        let renderer = Renderer::new(&gpu.device, format, field);
        Ok(Self {
            window,
            instance,
            surface,
            config,
            gpu,
            renderer,
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        // Minimized windows report zero, which a surface cannot have.
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.gpu.device, &self.config);
        }
    }

    fn draw(&mut self, mut frame: Frame) -> Result<(), Box<dyn Error>> {
        let image = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(image) | CurrentSurfaceTexture::Suboptimal(image) => {
                image
            }
            CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            CurrentSurfaceTexture::Lost => {
                self.surface = self.instance.create_surface(self.window.clone())?;
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return Ok(());
            }
            // The system asks for a redraw when the window shows again.
            CurrentSurfaceTexture::Occluded => return Ok(()),
            CurrentSurfaceTexture::Validation => {
                return Err("the window surface was rejected".into());
            }
        };
        let view = image.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.config.format.add_srgb_suffix()),
            ..Default::default()
        });
        frame.size = [self.config.width, self.config.height];
        self.renderer.draw(&self.gpu, &view, &frame);
        self.window.pre_present_notify();
        self.gpu.queue.present(image);
        Ok(())
    }
}

impl App {
    fn redraw(&self) {
        if let Some(screen) = &self.screen {
            screen.window.request_redraw();
        }
    }

    fn fail(&mut self, events: &ActiveEventLoop, error: Box<dyn Error>) {
        self.failure = Some(error);
        events.exit();
    }

    fn draw(&mut self, events: &ActiveEventLoop) {
        let Some(screen) = &mut self.screen else {
            return;
        };
        // Smooth edges cost four times as much. Skip them while things move, and
        // on dense displays where the pixels are too small to need it.
        let still = self.drag.is_none();
        let coarse = screen.window.scale_factor() < 1.5;
        let frame = Frame {
            camera: self.camera,
            size: [0, 0],
            samples: if still && coarse { 2 } else { 1 },
            show_bones: self.show_bones,
        };
        if let Err(error) = screen.draw(frame) {
            self.fail(events, error);
        }
    }

    fn moved(&mut self, to: PhysicalPosition<f64>) {
        let from = std::mem::replace(&mut self.cursor, to);
        let (Some((_, drag)), Some(screen)) = (self.drag, &self.screen) else {
            return;
        };
        let height = f64::from(screen.config.height);
        let dx = ((to.x - from.x) / height) as f32;
        let dy = ((to.y - from.y) / height) as f32;
        match drag {
            Drag::Orbit => self.camera.orbit(dx, dy),
            Drag::Pan => self.camera.pan(dx, dy),
        }
        self.redraw();
    }

    fn button(&mut self, button: MouseButton, state: ElementState) {
        match (state, self.drag) {
            (ElementState::Pressed, None) => {
                let drag = match button {
                    MouseButton::Left if !self.modifiers.shift_key() => Drag::Orbit,
                    MouseButton::Left | MouseButton::Right | MouseButton::Middle => Drag::Pan,
                    _ => return,
                };
                self.drag = Some((button, drag));
            }
            (ElementState::Released, Some((held, _))) if held == button => {
                self.drag = None;
                self.redraw();
            }
            _ => {}
        }
    }

    fn zoom(&mut self, amount: f32) {
        self.camera.zoom(amount);
        self.redraw();
    }

    fn key(&mut self, events: &ActiveEventLoop, key: Key) {
        match key.as_ref() {
            Key::Named(NamedKey::Escape) => events.exit(),
            Key::Character("b" | "B") => self.show_bones = !self.show_bones,
            Key::Character("r" | "R") => self.camera = self.home,
            _ => return,
        }
        self.redraw();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        match Screen::open(events, &self.field) {
            Ok(screen) => self.screen = Some(screen),
            Err(error) => self.fail(events, error),
        }
        self.redraw();
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::RedrawRequested => self.draw(events),
            WindowEvent::Resized(size) => {
                if let Some(screen) = &mut self.screen {
                    screen.resize(size.width, size.height);
                }
                self.redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::CursorMoved { position, .. } => self.moved(position),
            WindowEvent::MouseInput { state, button, .. } => self.button(button, state),
            WindowEvent::MouseWheel { delta, .. } => self.zoom(match delta {
                MouseScrollDelta::LineDelta(_, y) => y * 0.12,
                MouseScrollDelta::PixelDelta(by) => by.y as f32 * 0.003,
            }),
            WindowEvent::PinchGesture { delta, .. } => self.zoom(delta as f32),
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                self.key(events, event.logical_key);
            }
            _ => {}
        }
    }
}
