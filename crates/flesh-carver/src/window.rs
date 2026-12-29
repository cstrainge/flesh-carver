//! The window: it tells the [`App`] what the hand does, and shows what the app says.

use std::{
    error::Error,
    path::PathBuf,
    time::{Duration, Instant},
};

use flesh_viewport::{
    LOST, OrbitCamera,
    app::{self, App, Errand, Picked},
    hand::{Key, Modifiers, MouseButton, Point, Sheet},
    shelf::Creature,
    watch::Watch,
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseScrollDelta, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{self, NamedKey},
    window::WindowId,
};

use crate::{about, pen::Touches, screen::Screen, side, ui};

/// How often the graphics card may give up within a minute.
const MOST_LOSSES: usize = 2;
/// How often to look whether the graphics card is done with the last image.
const BUSY_CHECK: Duration = Duration::from_millis(1);

struct Shell {
    app: App,
    context: egui::Context,
    /// Brings back what the errands found.
    returns: EventLoopProxy<Picked>,
    /// Where the pointer is, in pixels.
    cursor: Point,
    touches: Touches,
    held: Modifiers,
    screen: Option<Screen>,
    /// When the graphics card gave up.
    losses: Vec<Instant>,
    failure: Option<Box<dyn Error>>,
    /// What the title bar says.
    title: String,
}

/// Opens the window and stays until it closes.
pub fn run(
    creature: Creature,
    camera: OrbitCamera,
    show_bones: bool,
) -> Result<(), Box<dyn Error>> {
    let mut events = EventLoop::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        // Its Quit would close the window without asking about unsaved work.
        events.with_default_menu(false);
    }
    let events = events.build()?;
    let context = egui::Context::default();
    ui::set_look(&context);
    let mut app = app::start(creature, camera, show_bones);
    app.give_timeline();
    app.set_build(env!("FLESH_BUILD"));
    let mut shell = Shell {
        app,
        context,
        returns: events.create_proxy(),
        cursor: Point::default(),
        touches: Touches::default(),
        held: Modifiers::default(),
        screen: None,
        losses: Vec::new(),
        failure: None,
        title: String::new(),
    };
    events.run_app(&mut shell)?;
    shell.failure.map_or(Ok(()), Err)
}

impl Shell {
    fn fail(&mut self, events: &ActiveEventLoop, error: Box<dyn Error>) {
        self.failure = Some(error);
        events.exit();
    }

    /// Starts over with the graphics card if it has given up. The creature is not on there, so
    /// nothing is lost. Returns whether there is a screen that works.
    fn recover(&mut self, events: &ActiveEventLoop) -> bool {
        let Some(screen) = self.screen.take_if(|screen| screen.is_lost()) else {
            return self.screen.is_some();
        };
        let now = Instant::now();
        self.losses.retain(|at| now - *at < Duration::from_secs(60));
        self.losses.push(now);
        if self.losses.len() > MOST_LOSSES {
            // Each time disturbs all other programs as well.
            self.fail(events, LOST.into());
            return false;
        }
        let window = screen.window.clone();
        // A window has only one surface.
        drop(screen);
        // The old one would only send what changes in the pictures of the panels.
        let context = egui::Context::default();
        ui::set_look(&context);
        let memory = self.context.memory(|memory| memory.clone());
        context.memory_mut(|there| *there = memory);
        context.data_mut(|data| data.remove_by_type::<egui::TextureHandle>());
        self.context = context;
        match Screen::on(window, events, &self.context) {
            Ok(screen) => {
                screen.window.request_redraw();
                self.screen = Some(screen);
                true
            }
            Err(error) => {
                self.fail(events, error);
                false
            }
        }
    }

    /// Tells the app what the window and its panels are like now.
    fn update(&mut self) {
        if let Some(screen) = &self.screen {
            self.app.set_sheet(Sheet {
                size: screen.size(),
                scale: screen.window.scale_factor(),
            });
        }
        let scale = f64::from(self.context.pixels_per_point());
        let at = egui::pos2(
            (self.cursor.x / scale) as f32,
            (self.cursor.y / scale) as f32,
        );
        self.app.set_panels(
            ui::covers(&self.context, at),
            self.context.egui_wants_keyboard_input() || self.app.searches(),
        );
    }

    /// Does what the app cannot do by itself.
    fn follow(&mut self, events: &ActiveEventLoop) {
        if self.app.leaves_field() {
            self.context.memory_mut(|memory| {
                if let Some(field) = memory.focused() {
                    memory.surrender_focus(field);
                }
            });
        }
        if self.app.unfolds() {
            side::fold(&self.context, false);
        }
        for errand in self.app.errands() {
            self.run_errand(errand);
        }
        if self.app.is_done() {
            events.exit();
        }
        if self.app.wants_drawing()
            && let Some(screen) = &self.screen
        {
            screen.window.request_redraw();
        }
    }

    /// Runs it on the side, so that it does not hold up the window.
    fn run_errand(&self, errand: Errand) {
        let returns = self.returns.clone();
        // It fails if the window is gone, and then nobody needs the answer.
        let bring = move |picked| drop(returns.send_event(picked));
        match errand {
            Errand::File {
                dialog,
                saves,
                picked,
            } => {
                let dialog = match &self.screen {
                    Some(screen) => dialog.set_parent(&*screen.window),
                    None => *dialog,
                };
                // Dialogs have to be opened from here, and can be waited for elsewhere.
                let file: std::pin::Pin<Box<dyn Future<Output = _> + Send>> = if saves {
                    Box::pin(dialog.save_file())
                } else {
                    Box::pin(dialog.pick_file())
                };
                std::thread::spawn(move || {
                    if let Some(file) = pollster::block_on(file) {
                        bring(picked(PathBuf::from(file.path())));
                    }
                });
            }
            Errand::Watch(mut watch) => {
                std::thread::spawn(move || {
                    while !watch.is_over() {
                        std::thread::sleep(Watch::PAUSE);
                        if watch.look() {
                            bring(Picked::Touched);
                        }
                    }
                });
            }
            Errand::Work(work) => {
                std::thread::spawn(move || bring(work()));
            }
        }
    }

    fn draw(&mut self, events: &ActiveEventLoop) {
        if !self.recover(events) {
            return;
        }
        let now = Instant::now();
        if self.screen.as_ref().is_some_and(Screen::is_busy) {
            events.set_control_flow(ControlFlow::WaitUntil(now + BUSY_CHECK));
            return;
        }
        self.update();
        self.app.go_on_to(now);
        let title = self.app.title();
        if let Some(screen) = &self.screen
            && title != self.title
        {
            screen.window.set_title(&title);
            self.title = title;
        }
        #[cfg(target_os = "macos")]
        if let Some(screen) = &self.screen {
            use winit::platform::macos::WindowExtMacOS;
            screen.window.set_document_edited(self.app.is_unsaved());
        }

        let Some(screen) = &mut self.screen else {
            return;
        };
        let mut actions = Vec::new();
        let mut answer = None;
        let desk = self.app.desk();
        let output = screen.lay_out(|ui| {
            ui::show(ui, &desk, &mut actions);
            let leftover = self.app.leftover();
            answer = leftover.and_then(|leftover| ui::offer(ui.ctx(), leftover));
        });
        let brush = desk.ring.as_ref().map(|ring| ring.at);
        drop(desk);
        self.app.set_brush(brush);
        let acted = !actions.is_empty() || answer.is_some();
        let is_pressing = self.context.input(|input| input.pointer.any_down());
        self.update();
        self.app.answer(actions, answer, is_pressing);
        self.follow(events);
        if self.app.is_done() {
            return;
        }

        let (frame, is_still) = self.app.frame();
        let Some(screen) = &mut self.screen else {
            return;
        };
        if let Some(studio) = self.app.changed() {
            screen.load(studio);
        } else if screen.has_more_come() {
            screen.load(self.app.studio());
        }
        if let Err(error) = screen.get_ready(self.app.studio()) {
            return self.fail(events, error);
        }
        let shutter = self.app.shutter();
        let again = match screen.draw(frame, output, is_still, shutter) {
            Ok(again) => again,
            Err(_) if screen.is_lost() => {
                screen.window.request_redraw();
                return;
            }
            Err(error) => return self.fail(events, error),
        };
        self.app.drawn();
        if screen.is_lost() {
            screen.window.request_redraw();
        }
        let next = again.into_iter().chain(self.app.next_change(now)).min();
        // The panels show what was there before the actions.
        if acted || next.is_some_and(|at| at <= Instant::now()) {
            screen.window.request_redraw();
        }
        events.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl ApplicationHandler<Picked> for Shell {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. })
            && let Some(screen) = &self.screen
        {
            screen.window.request_redraw();
        }
    }

    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        match Screen::open(events, &self.context) {
            Ok(screen) => {
                screen.window.request_redraw();
                self.screen = Some(screen);
            }
            Err(error) => self.fail(events, error),
        }
        #[cfg(target_os = "macos")]
        {
            crate::mac::show_icon();
            crate::mac::catch_quit(self.returns.clone());
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, picked: Picked) {
        #[cfg(target_os = "macos")]
        let quits = matches!(picked, Picked::Quit);
        self.update();
        self.app.pick_up(picked);
        #[cfg(target_os = "macos")]
        if quits
            && self.app.asks_to_save()
            && let Some(screen) = &self.screen
        {
            // The window may be behind others or in the Dock, and it has a question.
            screen.window.set_minimized(false);
            screen.window.focus_window();
        }
        self.follow(events);
        if let Some(screen) = &self.screen {
            screen.window.request_redraw();
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        // While a name is being typed, keys are for that, except a few. All others are for the
        // table.
        let is_key = matches!(event, WindowEvent::KeyboardInput { .. });
        let is_typing = self.context.egui_wants_keyboard_input() || self.app.searches();
        if (!is_key || is_typing)
            && let Some(screen) = &mut self.screen
        {
            screen.tell_panels(&event);
        }
        let mut touched = None;
        if let WindowEvent::Touch(touch) = &event {
            touched = self.touches.follow(touch);
        }
        match &event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Point::new(position.x, position.y);
            }
            WindowEvent::Touch(touch) if touched.is_some() => {
                self.cursor = Point::new(touch.location.x, touch.location.y);
            }
            _ => {}
        }
        self.update();
        match event {
            WindowEvent::CloseRequested => self.app.quit(),
            WindowEvent::RedrawRequested => return self.draw(events),
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                #[cfg(target_os = "macos")]
                if !is_typing
                    && self.held.logo
                    && event.logical_key == keyboard::Key::Character("h".into())
                {
                    use winit::platform::macos::ActiveEventLoopExtMacOS;
                    return events.hide_application();
                }
                match key(event.logical_key) {
                    Some(key) if event.repeat && App::ignores_repeats(&key) => {}
                    // The creature is out of reach behind it, for keys as well.
                    Some(key) if about::is_open(&self.context) && !self.app.asks_to_save() => {
                        let quits = (self.held.logo || self.held.control)
                            && key == Key::Character("q".into());
                        if quits {
                            self.app.key(key);
                        } else if key == Key::Escape {
                            about::close(&self.context);
                            if let Some(screen) = &self.screen {
                                screen.window.request_redraw();
                            }
                        }
                    }
                    Some(key) => self.app.key(key),
                    None => {}
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(key) = key(event.logical_key) {
                    self.app.key_up(&key);
                }
            }
            WindowEvent::Focused(false) => self.app.look_away(),
            WindowEvent::Resized(size) => {
                if let Some(screen) = &mut self.screen {
                    screen.resize(size.width, size.height);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let held = modifiers.state();
                self.held = Modifiers {
                    shift: held.shift_key(),
                    control: held.control_key(),
                    alt: held.alt_key(),
                    logo: held.super_key(),
                };
                self.app.set_modifiers(self.held);
            }
            WindowEvent::CursorMoved { .. } => self.app.moved(self.cursor),
            WindowEvent::Touch(_) => {
                if let Some(deed) = touched {
                    self.app.set_pen(deed.pen);
                    self.app.moved(self.cursor);
                    if let Some(is_down) = deed.button {
                        self.app.button(MouseButton::Left, is_down);
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    winit::event::MouseButton::Left => Some(MouseButton::Left),
                    winit::event::MouseButton::Right => Some(MouseButton::Right),
                    winit::event::MouseButton::Middle => Some(MouseButton::Middle),
                    _ => None,
                };
                if let Some(button) = button {
                    self.app.button(button, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => self.app.wheel(match delta {
                MouseScrollDelta::LineDelta(x, y) => [x * 0.12, y * 0.12],
                MouseScrollDelta::PixelDelta(by) => [by.x, by.y].map(|by| by as f32 * 0.003),
            }),
            WindowEvent::PinchGesture { delta, .. } => self.app.pinch(delta as f32),
            WindowEvent::DroppedFile(path) => self.app.drop_file(path),
            _ => {}
        }
        self.follow(events);
        // A key that means nothing changes nothing.
        if (!is_key || is_typing)
            && let Some(screen) = &self.screen
        {
            screen.window.request_redraw();
        }
    }
}

/// The key, if it means something to the app.
fn key(key: keyboard::Key) -> Option<Key> {
    Some(match key {
        keyboard::Key::Character(text) => Key::Character(text.to_string()),
        keyboard::Key::Named(NamedKey::Enter) => Key::Enter,
        keyboard::Key::Named(NamedKey::Escape) => Key::Escape,
        keyboard::Key::Named(NamedKey::Space) => Key::Space,
        keyboard::Key::Named(NamedKey::Delete) => Key::Delete,
        keyboard::Key::Named(NamedKey::Backspace) => Key::Backspace,
        keyboard::Key::Named(NamedKey::PageUp) => Key::PageUp,
        keyboard::Key::Named(NamedKey::PageDown) => Key::PageDown,
        _ => return None,
    })
}
