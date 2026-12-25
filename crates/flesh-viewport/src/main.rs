use std::{
    error::Error, f32::consts::TAU, path::PathBuf, process::ExitCode, sync::Arc, time::Instant,
};

use flesh_creature::{Document, SaveError};
use flesh_kernel::{Follow, Vec3};
use flesh_viewport::{Frame, Gpu, Mode, OrbitCamera, Renderer, Studio, clawed_arm, snapshot};
use wgpu::CurrentSurfaceTexture;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{CursorIcon, Window, WindowId},
};

const USAGE: &str = "\
Usage: flesh-viewport [CREATURE.flesh] [options]

Opens a creature in the viewport, or a demo arm if no file is given. A file that
does not exist yet starts out as a ball of clay.

  --set NAME=VALUE Move one of the creature's sliders. Can be repeated
  --shot FILE.png  Write an image instead of opening a window
  --size WxH       Image size (default 1600x1000)
  --yaw DEGREES    Camera angle around the creature
  --pitch DEGREES  Camera angle above it
  --zoom FACTOR    2 is twice as close
  --bend DEGREES   Close the demo arm's elbow, or open it if negative
  --no-bones       Hide the armature lines

Everything you do to a creature is saved as you do it: its shape in its .flesh file,
its scars and pose in a .carve file next to it.

In the window: drag a joint by its marker, drag on the flesh to scar it, and
drag beside it to orbit.
  Tab               Switch between stretching the body (square markers), moving
                    its limbs (round ones) and growing new ones (plus signs)
  Drag while growing     Pull a limb out of the body, or make one longer
  Space while pulling    Leave a joint there and keep pulling
  Scroll, [ and ] while pulling  Thicker or thinner
  Delete, Backspace      Cut off the joint under the cursor and all beyond it, or
                    wipe off the scar under it
  Ctrl- or Cmd-drag a square     Stretch to it alone, without the limb beyond it
  Up, Down          Bend the elbow
  Space             Flex the elbow until you press it again
  Ctrl or Cmd+Z     Undo the last change, or with Shift, redo it
  [ and ]           Narrower or wider scars
  Alt-drag          Orbit, even on the flesh
  Shift- or right-drag, scroll   Pan, zoom
  B                 Hide the bones, so every drag on the flesh scars it
  R, Esc            Reset the camera, quit";

/// How close to a joint counts as on it, in pixels of a window 900 high. The
/// markers are drawn at the same scale.
const HANDLE_REACH: f32 = 12.0;

fn title(mode: Mode) -> &'static str {
    match mode {
        Mode::Move => "FleshCarver: MOVE limbs by their joints (Tab to grow new ones)",
        Mode::Stretch => "FleshCarver: STRETCH the body by its joints (Tab to move instead)",
        Mode::Grow => {
            "FleshCarver: GROW limbs by dragging them out. Space adds a joint, scroll sets \
             the thickness (Tab to stretch)"
        }
    }
}

/// How long one flex of the elbow takes, there and back.
const FLEX_SECONDS: f32 = 4.0;

struct Options {
    creature: Option<PathBuf>,
    sliders: Vec<(String, f64)>,
    shot: Option<PathBuf>,
    size: [u32; 2],
    view: View,
    bend: f32,
    show_bones: bool,
}

/// Changes to the camera's starting view.
#[derive(Default)]
struct View {
    yaw: Option<f32>,
    pitch: Option<f32>,
    zoom: f32,
}

impl Options {
    /// Returns `None` when the user asked for help.
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Self>, String> {
        let mut options = Self {
            creature: None,
            sliders: Vec::new(),
            shot: None,
            size: [1600, 1000],
            view: View::default(),
            bend: 0.0,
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
                "--yaw" => options.view.yaw = Some(number(value()?)?.to_radians()),
                "--pitch" => {
                    let pitch = number(value()?)?.clamp(-89.0, 89.0);
                    options.view.pitch = Some(pitch.to_radians());
                }
                "--zoom" => {
                    let factor = number(value()?)?;
                    if factor <= 0.0 {
                        return Err("--zoom must be above 0".into());
                    }
                    options.view.zoom += factor.ln();
                }
                "--bend" => options.bend = number(value()?)?.to_radians(),
                "--no-bones" => options.show_bones = false,
                "--set" => {
                    let text = value()?;
                    let slider = text
                        .split_once('=')
                        .and_then(|(name, at)| Some((name.to_owned(), at.parse().ok()?)))
                        .filter(|(_, at): &(_, f64)| at.is_finite())
                        .ok_or(format!("--set needs NAME=VALUE, not {text:?}"))?;
                    options.sliders.push(slider);
                }
                _ if flag.starts_with('-') || options.creature.is_some() => {
                    return Err(format!("unknown option {flag:?}"));
                }
                _ => options.creature = Some(flag.into()),
            }
        }
        Ok(Some(options))
    }
}

fn main() -> ExitCode {
    let options = match Options::parse(std::env::args().skip(1)) {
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
    match load(&options).and_then(|studio| run(studio, options)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("flesh-viewport: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Builds the creature the options name, and prints what had to be left out.
fn load(options: &Options) -> Result<Studio, Box<dyn Error>> {
    let Some(path) = &options.creature else {
        if !options.sliders.is_empty() {
            return Err("--set needs a creature file".into());
        }
        let (arm, joints) = clawed_arm();
        let mut studio = Studio::new(arm, joints);
        studio.set_bend(options.bend);
        return Ok(studio);
    };
    let is_new = !path.exists() && path.extension().is_some_and(|e| e == "flesh");
    let mut document = if is_new {
        eprintln!(
            "{} is new. It is saved with the first thing you do to it.",
            path.display()
        );
        Document::create(path)?
    } else {
        Document::open(path)?
    };
    let name = document.name().to_owned();
    for (slider, value) in &options.sliders {
        if !document.set_slider(slider, *value) {
            let names = document.sliders().join(", ");
            return Err(format!("no slider {slider:?}. {name} has: {names}").into());
        }
    }
    let body = document.build();
    for notice in body.notices.iter().chain(document.carving_notices()) {
        eprintln!("{notice}");
    }
    if let Some(armature) = body.armature {
        armature.compile()?;
    }
    Studio::open(document).ok_or_else(|| format!("{name} has nothing to draw yet").into())
}

fn run(studio: Studio, options: Options) -> Result<(), Box<dyn Error>> {
    let is_ball = studio.handles().len() == 1;
    let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
    if is_ball {
        // Leave room to pull limbs into, and look straight on, so that they come out
        // upright and level.
        camera.zoom(-1.3);
        (camera.yaw, camera.pitch) = (0.0, 0.0);
    }
    camera.yaw = options.view.yaw.unwrap_or(camera.yaw);
    camera.pitch = options.view.pitch.unwrap_or(camera.pitch);
    camera.zoom(options.view.zoom);
    if let Some(path) = &options.shot {
        let gpu = Gpu::open(&wgpu::Instance::default(), None)?;
        let frame = Frame {
            camera,
            size: options.size,
            samples: 3,
            show_bones: options.show_bones,

            show_plates: false,
            hot_handle: None,
            mode: Mode::default(),
        };
        return snapshot(&gpu, &studio, &frame, path);
    }
    let events = EventLoop::new()?;
    let mut app = App {
        studio,
        home: camera,
        camera,
        // There is nothing else to do with a ball yet.
        mode: if is_ball { Mode::Grow } else { Mode::default() },
        show_bones: options.show_bones,
        modifiers: ModifiersState::empty(),
        cursor: PhysicalPosition::default(),
        grabbed_at: PhysicalPosition::default(),
        drag: None,
        hot_handle: None,
        flexing: None,
        changed: false,
        screen: None,
        failure: None,
    };
    events.run_app(&mut app)?;
    app.failure.map_or(Ok(()), Err)
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Joint,
    Paint,
    Orbit,
    Pan,
}

struct App {
    studio: Studio,
    home: OrbitCamera,
    camera: OrbitCamera,
    mode: Mode,
    show_bones: bool,
    modifiers: ModifiersState,
    cursor: PhysicalPosition<f64>,
    /// Where the cursor was when it last took hold of a joint.
    grabbed_at: PhysicalPosition<f64>,
    /// The button that started the drag, and what it does.
    drag: Option<(MouseButton, Drag)>,
    /// The joint in hand, or the one a click would grab.
    hot_handle: Option<usize>,
    /// When the elbow started flexing, counted as if from fully open.
    flexing: Option<Instant>,
    /// Whether the creature differs from what the renderer has.
    changed: bool,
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
    fn open(events: &ActiveEventLoop, studio: &Studio, mode: Mode) -> Result<Self, Box<dyn Error>> {
        let attributes = Window::default_attributes()
            .with_title(title(mode))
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
        let renderer = Renderer::new(&gpu.device, format, studio);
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
        if let Some(start) = self.flexing {
            let phase = start.elapsed().as_secs_f32() / FLEX_SECONDS * TAU;
            self.studio.set_flex(0.5 - 0.5 * phase.cos());
            self.changed = true;
        }
        match self.drag {
            Some((_, Drag::Joint)) => self.pull(),
            Some(_) => {}
            None => self.hot_handle = self.handle_under_cursor(),
        }
        let Some(screen) = &mut self.screen else {
            return;
        };
        if std::mem::take(&mut self.changed) {
            screen.renderer.load(&screen.gpu.device, &self.studio);
        }
        // Smooth edges cost four times as much. Skip them while things move, and
        // on dense displays where the pixels are too small to need it.
        let still = self.drag.is_none() && self.flexing.is_none();
        let coarse = screen.window.scale_factor() < 1.5;
        let frame = Frame {
            camera: self.camera,
            size: [0, 0],
            samples: if still && coarse { 2 } else { 1 },
            show_bones: self.show_bones,

            show_plates: false,
            hot_handle: self.hot_handle,
            mode: self.mode,
        };
        if let Err(error) = screen.draw(frame) {
            self.fail(events, error);
        }
        if self.flexing.is_some() {
            self.redraw();
        }
    }

    /// A point of the window, in window heights right and up from its middle.
    fn place(screen: &Screen, at: PhysicalPosition<f64>) -> [f32; 2] {
        let [width, height] = [screen.config.width, screen.config.height].map(f64::from);
        let x = (at.x - 0.5 * width) / height;
        let y = (0.5 * height - at.y) / height;
        [x as f32, y as f32]
    }

    /// The ray under a point of the window.
    fn ray(&self, screen: &Screen, at: PhysicalPosition<f64>) -> Vec3 {
        let [x, y] = Self::place(screen, at);
        self.camera.ray(x, y)
    }

    fn handle_under_cursor(&self) -> Option<usize> {
        let screen = self.screen.as_ref().filter(|_| self.show_bones)?;
        if self.modifiers.shift_key() || self.modifiers.alt_key() {
            return None;
        }
        let height = screen.config.height as f32;
        let reach = HANDLE_REACH * (height / 900.0).max(1.0) / height;
        let at = Self::place(screen, self.cursor);
        self.studio.handle_near(&self.camera, at, reach)
    }

    /// Takes hold of the joint under the cursor, if there is one. To grow a limb,
    /// the flesh will do.
    fn grab(&mut self) -> bool {
        let handle = self.handle_under_cursor();
        if let (Some(screen), None, Mode::Grow) = (&self.screen, handle, self.mode) {
            let ray = self.ray(screen, self.cursor);
            let grabbed = self.studio.grab_flesh(&self.camera, ray);
            if grabbed {
                self.grabbed_at = self.cursor;
                self.flexing = None;
            }
            return grabbed;
        }
        let (Some(screen), Some(handle)) = (&self.screen, handle) else {
            return false;
        };
        let ray = self.ray(screen, self.cursor);
        self.studio.grab(handle, &self.camera, ray, self.mode);
        self.hot_handle = Some(handle);
        self.grabbed_at = self.cursor;
        // A limb that swings on its own is hard to shape.
        self.flexing = None;
        true
    }

    /// Brings the joint in hand to the cursor.
    fn pull(&mut self) {
        let Some(screen) = &self.screen else {
            return;
        };
        if self.cursor == self.grabbed_at {
            return;
        }
        let follow = if self.modifiers.control_key() || self.modifiers.super_key() {
            Follow::Nothing
        } else {
            Follow::Limb
        };
        let ray = self.ray(screen, self.cursor);
        self.studio.pull(self.camera.eye(), ray, follow);
        self.hot_handle = self.studio.held();
        self.changed = true;
    }

    fn moved(&mut self, to: PhysicalPosition<f64>) {
        let from = std::mem::replace(&mut self.cursor, to);
        let Some(screen) = &self.screen else {
            return;
        };
        let Some((_, drag)) = self.drag else {
            self.point();
            return;
        };
        let height = f64::from(screen.config.height);
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let turn = [(dx / height) as f32, (dy / height) as f32];
        match drag {
            Drag::Orbit => self.camera.orbit(turn[0], turn[1]),
            Drag::Pan => self.camera.pan(turn[0], turn[1]),
            // Drawing moves the joint, so a fast mouse costs nothing extra.
            Drag::Joint => {}
            Drag::Paint => {
                // A fast hand skips pixels. Fill in the path it took.
                let steps = (dx.hypot(dy) / height * 250.0).ceil().max(1.0);
                let rays: Vec<Vec3> = (1..=steps as usize)
                    .map(|i| {
                        let t = i as f64 / steps;
                        self.ray(
                            screen,
                            PhysicalPosition::new(from.x + dx * t, from.y + dy * t),
                        )
                    })
                    .collect();
                for ray in rays {
                    self.studio.drag(self.camera.eye(), ray);
                }
                self.changed = true;
            }
        }
        self.redraw();
    }

    /// Tells the artist if their work is not on disk. It is still on the table.
    fn report(&self, saved: Result<(), SaveError>) {
        let title = match saved {
            Ok(()) => title(self.mode).to_owned(),
            Err(error) => {
                eprintln!("{error}");
                format!("NOT SAVED: {error}")
            }
        };
        if let Some(screen) = &self.screen {
            screen.window.set_title(&title);
        }
    }

    /// Shows what a drag from here would do.
    fn point(&self) {
        if let Some(screen) = &self.screen {
            let handle = self.handle_under_cursor();
            if handle != self.hot_handle {
                screen.window.request_redraw();
            }
            if handle.is_some() {
                screen.window.set_cursor(match self.mode {
                    Mode::Grow => CursorIcon::Copy,
                    _ => CursorIcon::Move,
                });
                return;
            }
            let ray = self.ray(screen, self.cursor);
            let hit = self.studio.flesh().raycast(self.camera.eye(), ray);
            screen.window.set_cursor(match hit {
                Some(_) if !self.modifiers.alt_key() && !self.modifiers.shift_key() => {
                    match self.mode {
                        Mode::Grow => CursorIcon::Copy,
                        _ => CursorIcon::Crosshair,
                    }
                }
                _ => CursorIcon::Grab,
            });
        }
    }

    fn button(&mut self, button: MouseButton, state: ElementState) {
        match (state, self.drag) {
            (ElementState::Pressed, None) => {
                let drag = match button {
                    MouseButton::Left if self.modifiers.shift_key() => Drag::Pan,
                    MouseButton::Left if self.modifiers.alt_key() => Drag::Orbit,
                    MouseButton::Left if self.grab() => Drag::Joint,
                    MouseButton::Left if self.press() => Drag::Paint,
                    MouseButton::Left => Drag::Orbit,
                    MouseButton::Right | MouseButton::Middle => Drag::Pan,
                    _ => return,
                };
                self.drag = Some((button, drag));
                self.redraw();
            }
            (ElementState::Released, Some((held, _))) if held == button => {
                self.let_go();
                self.point();
                self.redraw();
            }
            _ => {}
        }
    }

    /// Finishes the drag that is going on, if any, and saves what it did.
    fn let_go(&mut self) {
        match self.drag.take() {
            Some((_, Drag::Joint)) => {
                self.pull();
                let saved = self.studio.drop_joint();
                self.report(saved);
                self.changed = true;
            }
            Some((_, Drag::Paint)) => {
                let saved = self.studio.release();
                self.report(saved);
                self.changed = true;
            }
            _ => {}
        }
    }

    /// Closes the window, without losing what is still in hand.
    fn quit(&mut self, events: &ActiveEventLoop) {
        self.let_go();
        events.exit();
    }

    /// Puts the brush down, if there is flesh under the cursor.
    fn press(&mut self) -> bool {
        let Some(screen) = &self.screen else {
            return false;
        };
        let ray = self.ray(screen, self.cursor);
        self.studio.press(self.camera.eye(), ray)
    }

    fn toggle_flexing(&mut self) {
        self.flexing = match self.flexing {
            Some(_) => None,
            // Picks up from the current angle instead of jumping.
            None => {
                let phase = (1.0 - 2.0 * self.studio.flex()).clamp(-1.0, 1.0).acos();
                let elapsed = std::time::Duration::from_secs_f32(phase / TAU * FLEX_SECONDS);
                Instant::now().checked_sub(elapsed)
            }
        };
    }

    fn nudge(&mut self, degrees: f32) {
        self.flexing = None;
        self.studio
            .set_bend(self.studio.bend() + degrees.to_radians());
    }

    /// Scrolling brings the creature closer, or thickens what is in hand.
    fn scroll(&mut self, amount: f32) {
        if matches!(self.drag, Some((_, Drag::Joint))) {
            self.thicken(amount.exp());
        } else {
            self.zoom(amount);
        }
    }

    fn thicken(&mut self, factor: f32) {
        self.studio.thicken(factor);
        self.changed = true;
        self.redraw();
    }

    /// Cuts off the joint under the cursor, or wipes off the scar there.
    fn delete(&mut self) {
        let Some(handle) = self.handle_under_cursor() else {
            if let Some(screen) = &self.screen {
                let ray = self.ray(screen, self.cursor);
                let erased = self.studio.erase(self.camera.eye(), ray);
                self.report(erased.map(|_| ()));
            }
            return;
        };
        self.flexing = None;
        match self.studio.delete(handle) {
            Ok(true) => self.report(Ok(())),
            Ok(false) => {
                if let Some(screen) = &self.screen {
                    let problem = "This joint has to stay: the body starts there, or it comes \
                                   from another creature";
                    screen.window.set_title(problem);
                }
            }
            error => self.report(error.map(|_| ())),
        }
        self.hot_handle = None;
    }

    fn zoom(&mut self, amount: f32) {
        self.camera.zoom(amount);
        self.redraw();
    }

    fn key(&mut self, events: &ActiveEventLoop, key: Key) {
        let command = self.modifiers.control_key() || self.modifiers.super_key();
        // Undoing half a stroke would leave the brush with nothing to draw on, and
        // a joint in hand should only go where the hand goes.
        let pulling = matches!(self.drag, Some((_, Drag::Joint)));
        let painting = matches!(self.drag, Some((_, Drag::Paint)));
        match key.as_ref() {
            Key::Named(NamedKey::Escape) => self.quit(events),
            Key::Named(NamedKey::Tab) if !pulling => {
                self.mode = match self.mode {
                    Mode::Stretch => Mode::Move,
                    Mode::Move => Mode::Grow,
                    Mode::Grow => Mode::Stretch,
                };
                self.report(Ok(()));
            }
            Key::Named(NamedKey::Space) if !pulling => self.toggle_flexing(),
            Key::Named(NamedKey::Space) => {
                self.pull();
                let saved = self.studio.plant();
                self.grabbed_at = self.cursor;
                self.report(saved);
            }
            Key::Named(NamedKey::Delete | NamedKey::Backspace) if self.drag.is_none() => {
                self.delete();
            }
            Key::Character("[") if pulling => self.thicken(0.9),
            Key::Character("]") if pulling => self.thicken(1.0 / 0.9),
            Key::Named(NamedKey::ArrowUp) if !pulling => self.nudge(4.0),
            Key::Named(NamedKey::ArrowDown) if !pulling => self.nudge(-4.0),
            Key::Character("z" | "Z") if command && !painting && !pulling => {
                let saved = if self.modifiers.shift_key() {
                    self.studio.redo()
                } else {
                    self.studio.undo()
                };
                self.report(saved);
            }
            Key::Character("[") => self.studio.resize_brush(0.8),
            Key::Character("]") => self.studio.resize_brush(1.25),
            Key::Character("b" | "B") => self.show_bones = !self.show_bones,
            Key::Character("r" | "R") => {
                // The creature may have outgrown its first view.
                let fit = OrbitCamera::framing(self.studio.flesh().bounding_sphere());
                self.camera = if fit.distance > self.home.distance {
                    OrbitCamera {
                        yaw: self.home.yaw,
                        pitch: self.home.pitch,
                        ..fit
                    }
                } else {
                    self.home
                };
            }
            _ => return,
        }
        self.changed = true;
        self.redraw();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        match Screen::open(events, &self.studio, self.mode) {
            Ok(screen) => self.screen = Some(screen),
            Err(error) => self.fail(events, error),
        }
        self.redraw();
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.quit(events),
            WindowEvent::RedrawRequested => self.draw(events),
            WindowEvent::Resized(size) => {
                if let Some(screen) = &mut self.screen {
                    screen.resize(size.width, size.height);
                }
                self.redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                match self.drag {
                    Some(_) => self.redraw(),
                    None => self.point(),
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.moved(position),
            WindowEvent::MouseInput { state, button, .. } => self.button(button, state),
            WindowEvent::MouseWheel { delta, .. } => self.scroll(match delta {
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
