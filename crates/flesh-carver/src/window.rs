//! The window: it tells the [`App`] what the hand does, and shows what the app says.

use std::{
    error::Error,
    path::PathBuf,
    process::ExitCode,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use flesh_viewport::{
    Frame, OrbitCamera, Print, Tool,
    app::{self, App, Errand, Picked, Wants},
    colors::{ALARM, BONE, Color, DIM, EDGE, OUT, OXBLOOD, PANEL, RAISED},
    desk::{Action, Opening, Saved, WHICH},
    export::{HERO, NORMAL, Parcel, SMALLER, TEXTURES},
    hand::{self, CursorIcon, Key, Point, Sheet},
    keymap, launch,
    marks::marks,
    portrait::Sitting,
    recovery::Answer,
    shelf::{self, Creature},
    watch::Watch,
};
use gpui::{
    AnyElement, Bounds, ContentMask, Context, CursorStyle, DragMoveEvent, ExternalPaths,
    FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, ModifiersChangedEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, ScrollDelta, ScrollEvent,
    Task, Window, WindowBounds, WindowOptions, canvas, div, prelude::*, px, rgba, size,
};

use gpui_component::{Theme, ThemeMode};

use self::{note::Note, prefs::Preferences, search::Search};
#[cfg(target_os = "macos")]
use crate::live::{self, Live, Place};
use crate::{
    ahead::Ahead,
    bar::Bar,
    copied::Copied,
    help,
    look::{self, DEEP, FONT},
    menus, over,
    paint::{color as tint, paint},
    path::Path,
    pen::Pen,
    rooms::{Folds, Rooms},
    side::Side,
    stack::Stack,
    start::Grid,
    timeline::Time,
    view::{Sharpness, View},
    wheel,
};

/// How often to look whether hair can be drawn.
const MORE_CHECK: Duration = Duration::from_millis(100);
/// How often to look whether the creature can be drawn better than roughly.
const BEST_CHECK: Duration = Duration::from_millis(250);

/// Without a file dialog on this system, the answer is there about this fast.
const NO_DIALOG: Duration = Duration::from_secs(3);

fn has_zenity() -> bool {
    let paths = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&paths).any(|folder| folder.join("zenity").is_file())
}

const MORE_USAGE: &str = "\
The window also knows:
  --copy           Show the creature the way Windows has to, through memory";

pub fn main() -> ExitCode {
    if let Some(ended) = flesh_cli::run(std::env::args().skip(1)) {
        return ended;
    }
    let mut copies = cfg!(not(target_os = "macos"));
    let mut check = None;
    let mut rest = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--copy" => copies = true,
            "--check" if cfg!(all(feature = "check", target_os = "macos")) => {
                check = args.next().map(PathBuf::from);
            }
            _ => rest.push(arg),
        }
    }
    let more = format!("{}\n\n{MORE_USAGE}", flesh_cli::USAGE);
    launch::run(rest.into_iter(), &more, |creature, camera| {
        run(creature, camera, copies, check)
    })
}

#[cfg(target_os = "linux")]
fn platform() -> Result<Rc<dyn gpui::Platform>, Box<dyn Error>> {
    Ok(gpui_platform_linux::current_platform(false))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn platform() -> Result<Rc<dyn gpui::Platform>, Box<dyn Error>> {
    #[cfg(target_os = "macos")]
    let platform = gpui_platform_macos::MacPlatform::new(false);
    #[cfg(target_os = "windows")]
    let platform = gpui_platform_windows::WindowsPlatform::new(false)?;
    Ok(Rc::new(platform))
}

fn run(
    creature: Creature,
    camera: OrbitCamera,
    copies: bool,
    check: Option<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    #[cfg(target_os = "macos")]
    eprintln!(
        "flesh-carver: this window once made a Mac's graphics card restart, and has not been tried \
         on one since. Save your work in other programs first."
    );
    let mut app = app::start(creature, camera);
    app.set_build(env!("FLESH_BUILD"));
    let shelf = flesh_cli::plugins::Shelf::standard(flesh_plugins::Way::Process);
    app.plug_in(Box::new(shelf));
    let platform = platform()?;
    let application = gpui::Application::with_platform(platform);
    #[cfg(target_os = "macos")]
    let files = crate::mac::files_from_finder(&application);
    application.run(move |cx: &mut gpui::App| {
        #[cfg(target_os = "macos")]
        crate::mac::show_icon();
        set_look(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        look::load_fonts(cx);
        let (bounds, display_id, placing) = place::opening(&app, cx);
        let options = WindowOptions {
            window_bounds: Some(bounds),
            display_id,
            window_min_size: Some(size(px(640.0), px(420.0))),
            // Linux finds the icon and the name by it, in packaging/linux/flesh-carver.desktop.
            app_id: Some("flesh-carver".into()),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title(&app.title());
            let shell = cx.new(|cx| Shell::new(app, window, cx));
            shell.update(cx, |shell, cx| {
                shell.placing = placing;
                // Before anything writes down what is open now.
                shell.put_panels();
                shell.begin(copies, window, cx);
                shell.watch_place(window, cx);
            });
            shell
        });
        cx.spawn(async move |cx| {
            let window = match opened.await {
                Ok(window) => window,
                Err(error) => {
                    eprintln!("flesh-carver: {error}");
                    return cx.update(|cx| cx.quit());
                }
            };
            #[cfg(all(feature = "check", target_os = "macos"))]
            if let Some(folder) = check {
                rehearsal::run(window, &folder, cx).await;
                cx.update(|cx| cx.quit());
            }
            #[cfg(not(all(feature = "check", target_os = "macos")))]
            let _ = check;
            #[cfg(target_os = "macos")]
            while let Ok(path) = files.recv().await {
                let open = |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                    window.activate_window();
                    shell.pick_up(Picked::Open(path), window, cx);
                };
                if window.update(cx, open).is_err() {
                    return;
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = window;
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}

/// Where the window opens. It fills a small screen, so that no part of it is ever outside.
fn first_bounds(screen: Option<Bounds<Pixels>>, cx: &gpui::App) -> WindowBounds {
    let wanted = size(px(1280.0), px(800.0));
    // The title bar has to fit as well.
    let room = size(px(40.0), px(80.0));
    match screen {
        Some(screen)
            if screen.size.width < wanted.width + room.width
                || screen.size.height < wanted.height + room.height =>
        {
            let least = size(px(640.0), px(420.0));
            let fits = (screen.size - room).max(&least);
            WindowBounds::Maximized(Bounds::centered_at(screen.center(), fits.min(&wanted)))
        }
        _ => WindowBounds::Windowed(Bounds::centered(None, wanted, cx)),
    }
}

mod about;
mod note;
mod place;
mod prefs;
#[cfg(all(feature = "check", target_os = "macos"))]
mod rehearsal;
pub mod search;
#[cfg(test)]
mod tests;

/// For what comes from `gpui-component`.
fn set_look(cx: &mut gpui::App) {
    gpui_component::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    let theme = Theme::global_mut(cx);
    theme.background = tint(PANEL).into();
    theme.foreground = tint(BONE).into();
    theme.caret = tint(BONE).into();
    theme.muted_foreground = tint(DIM).into();
    theme.selection = tint(OXBLOOD).into();
}

/// How often the graphics card may give up within a minute before the window leaves it alone.
const MOST_LOSSES: usize = 2;

pub struct Shell {
    pub app: App,
    pub bar: Bar,
    pub side: Side,
    pub time: Time,
    folds: Folds,
    placing: place::Placing,
    rooms: Rooms,
    pub(crate) help: help::Card,
    view: Option<View>,
    /// Whether what the hand did has to wait for the next image.
    is_behind: bool,
    ahead: Ahead,
    /// How many pictures the card had left when that was last looked at.
    images: usize,
    /// When this step began, and how long the program had waited for the card by then.
    step: (Instant, Duration),
    /// Why there is no view, if there never will be.
    problem: Option<String>,
    /// Whether the creature reaches the window as copied pictures.
    copies: bool,
    /// When the graphics card gave up lately.
    losses: Vec<Instant>,
    /// What the title bar says.
    title: String,
    sharpness: Sharpness,
    /// What shows, and since when nothing has been different.
    quiet: Option<(Frame, Instant)>,
    /// Where the small picture of the creature is taken from, while it is.
    sitting: Option<Sitting>,
    path: Path,
    pen: Option<Pen>,
    search: Option<Search>,
    note: Option<Note>,
    preferences: Option<Preferences>,
    pub menu: Option<menus::Open>,
    pub shows_about: bool,
    /// Whether the version was just copied.
    has_copied: bool,
    about_picture: Arc<gpui::Image>,
    icon: Arc<gpui::Image>,
    pub ball: over::Ball,
    pub stack: Stack,
    pub grid: Grid,
    /// The file that is held over the window, to be dropped on it.
    held: Option<PathBuf>,
    pub focus: FocusHandle,
    /// Draws again at that time.
    alarm: Option<(Instant, Task<()>)>,
}

impl Shell {
    fn new(mut app: App, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let shell = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let may_close = shell.update(cx, |this, cx| {
                this.app.quit();
                this.follow(window, cx);
                // It may ask what to do with unsaved work, and nothing else would draw that.
                cx.notify();
                this.app.is_done()
            });
            may_close.unwrap_or(true)
        });
        app.give_own_place();
        app.give_timeline();
        Self {
            app,
            bar: Bar::default(),
            side: Side::default(),
            time: Time::default(),
            help: help::Card::default(),
            folds: Folds::default(),
            placing: place::Placing::default(),
            rooms: Rooms::new([1280.0, 800.0], Folds::default()),
            view: None,
            is_behind: false,
            ahead: Ahead::default(),
            images: 0,
            step: (Instant::now(), Duration::ZERO),
            problem: None,
            copies: false,
            losses: Vec::new(),
            title: String::new(),
            sharpness: Sharpness::default(),
            quiet: None,
            sitting: None,
            path: Path::default(),
            pen: None,
            search: None,
            note: None,
            preferences: None,
            menu: None,
            shows_about: false,
            has_copied: false,
            about_picture: about::picture(),
            icon: Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                include_bytes!("../icon/window.png").to_vec(),
            )),
            ball: over::Ball::default(),
            stack: Stack::default(),
            grid: Grid::default(),
            held: None,
            focus,
            alarm: None,
        }
    }

    /// What only works with a real window and a graphics card.
    fn begin(&mut self, copies: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.pen = Pen::listen(window);
        #[cfg(target_os = "macos")]
        {
            // The event can come while GPUI is in the middle of something.
            let shell = cx.weak_entity();
            let context = window.to_async(cx);
            crate::mac::catch_quit(move || {
                let shell = shell.clone();
                let quit = context.spawn(async move |cx| {
                    let _ = shell.update_in(cx, |this, window, cx| {
                        // It may be behind others or in the Dock, and have a question.
                        window.activate_window();
                        this.pick_up(Picked::Quit, window, cx);
                    });
                });
                quit.detach();
            });
        }
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.app.look_away();
                this.follow(window, cx);
            }
        })
        .detach();
        self.copies = copies;
        self.app.wait_for_picture();
        warm_up(copies, window, cx);
    }

    /// Starts over with the graphics card after it has given up. The creature is not on there,
    /// so nothing is lost.
    fn start_card_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = None;
        self.is_behind = false;
        (self.ahead, self.images) = (Ahead::default(), 0);
        self.sharpness.reset();
        if self.may_try_again(Instant::now()) {
            // The window goes on meanwhile.
            cx.on_next_frame(window, |this, window, cx| {
                warm_up(this.copies, window, cx);
                cx.notify();
            });
        } else {
            self.problem = Some(
                "the graphics card keeps giving up. Save your creature and start Flesh Carver again"
                    .into(),
            );
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }

    /// Each time disturbs all other programs as well, so it is not tried forever.
    fn may_try_again(&mut self, now: Instant) -> bool {
        self.losses.retain(|at| now - *at < Duration::from_secs(60));
        self.losses.push(now);
        self.losses.len() <= MOST_LOSSES
    }

    fn arrive(&mut self, view: Result<View, String>, cx: &mut Context<Self>) {
        match view {
            Ok(mut view) => {
                if !self.app.is_bare() {
                    view.load(self.app.studio());
                }
                self.view = Some(view);
            }
            Err(problem) => self.problem = Some(problem),
        }
        cx.notify();
    }

    fn pick_up(&mut self, picked: Picked, window: &mut Window, cx: &mut Context<Self>) {
        self.app.pick_up(picked);
        self.follow(window, cx);
        cx.notify();
    }

    pub fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.act_all(vec![action], window, cx);
    }

    pub fn act_all(&mut self, actions: Vec<Action>, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_field(window, cx);
        self.close_menu(cx);
        self.side.open_layer = None;
        self.expect(&actions);
        self.app.answer(actions, None, false);
        self.follow(window, cx);
        cx.notify();
    }

    fn recover(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        self.app.answer(Vec::new(), Some(answer), false);
        self.follow(window, cx);
        cx.notify();
    }

    /// Does what the app cannot do by itself.
    pub fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Something waits until the typing is over.
        if self.app.leaves_field() {
            self.leave_field(window, cx);
            self.keep_note(window, cx);
            // Or it would go on waiting.
            self.app.set_panels(false, false);
            let closed = self.search.is_some().then_some(Action::Search(false));
            self.app.answer(closed.into_iter().collect(), None, false);
        }
        self.follow_search(window, cx);
        self.follow_note(window, cx);
        if self.app.import().is_some() {
            self.leave_preferences_field(window, cx);
        }
        if let Some(sight) = self.app.take_sight() {
            self.see(sight, window, cx);
        }
        if self.app.unfolds() {
            self.folds.side = Some(false);
        }
        for errand in self.app.errands() {
            self.run_errand(errand, window, cx);
        }
        if self.app.is_done() {
            self.keep_place(window, cx);
            cx.quit();
        }
        if self.app.wants_drawing() {
            cx.notify();
        }
    }

    /// Runs it on the side, so that it does not hold up the window.
    fn run_errand(&self, errand: Errand, window: &mut Window, cx: &mut Context<Self>) {
        match errand {
            Errand::File {
                dialog,
                wants,
                picked,
            } => {
                let dialog = dialog.set_parent(&*window);
                // Opening it here would call back into GPUI while it is busy with us.
                let asked = Instant::now();
                cx.spawn_in(window, async move |this, cx| {
                    let file = match wants {
                        Wants::Open => dialog.pick_file().await,
                        Wants::Save => dialog.save_file().await,
                        Wants::Folder => dialog.pick_folder().await,
                    };
                    if let Some(file) = file {
                        let picked = picked(PathBuf::from(file.path()));
                        // It fails if the window is gone, and then nobody needs the answer.
                        let _ =
                            this.update_in(cx, |this, window, cx| this.pick_up(picked, window, cx));
                    } else if cfg!(target_os = "linux")
                        && asked.elapsed() < NO_DIALOG
                        && !has_zenity()
                    {
                        let _ = this.update_in(cx, |this, window, cx| {
                            this.app.miss_dialog();
                            this.follow(window, cx);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            Errand::Watch(mut watch) => {
                cx.spawn_in(window, async move |this, cx| {
                    while !watch.is_over() {
                        cx.background_executor().timer(Watch::PAUSE).await;
                        // The file can be far away and slow.
                        let look = cx.background_spawn(async move { (watch.look(), watch) });
                        let is_news;
                        (is_news, watch) = look.await;
                        let bring =
                            |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                                this.pick_up(Picked::Touched, window, cx);
                            };
                        if is_news && this.update_in(cx, bring).is_err() {
                            return;
                        }
                    }
                })
                .detach();
            }
            Errand::Work(work) => {
                let work = cx.background_spawn(async move { work() });
                cx.spawn_in(window, async move |this, cx| {
                    let picked = work.await;
                    let _ = this.update_in(cx, |this, window, cx| this.pick_up(picked, window, cx));
                })
                .detach();
            }
        }
    }

    /// Goes on to this moment, before anything is laid out.
    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        let room = window.viewport_size();
        self.rooms = Rooms::new([room.width, room.height].map(f32::from), self.folds);
        self.rooms.brush = over::brush_width(&self.app.desk());
        self.rooms.sign = over::sign_width(&self.app.desk(), self.rooms.side > 0.0);
        self.rooms.opens_stack = self.stack.is_open();
        let desk = self.app.desk();
        let has_told = desk.message.is_some() && desk.choices.is_some();
        self.rooms.lay_hints(desk.shows_help || has_told);
        self.rooms
            .lay_help(desk.has_help_open && desk.choices.is_none());
        if self.app.desk().choices.is_none() {
            self.grid.close();
        }
        if self.app.desk().timeline.is_some() {
            self.rooms.time = self.rooms.timeline();
        } else {
            self.time.shows_moves = false;
            self.end_typing(false, window, cx);
        }
        let [_, _, width, height] = self.rooms.view();
        self.app.set_sheet(Sheet {
            size: [width, height].map(|side| ((side * scale).round() as u32).max(1)),
            scale: scale.into(),
        });
        // Until the last image is done, the hand may do whatever it likes, and only where it is
        // by then counts.
        self.is_behind = !self.is_due();
        if !self.is_behind {
            self.app.go_on_to(Instant::now());
        }
        self.keep_panels();
        window.set_window_edited(self.app.is_unsaved());
        let title = self.app.title();
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        let brush = self.app.desk().ring.map(|ring| ring.at);
        self.app.set_brush(brush);
        self.app.answer(Vec::new(), None, self.side.is_pulling());
        self.follow(window, cx);
    }

    /// Whether to go on to what the hand does now. If not, the picture before comes first.
    fn is_due(&mut self) -> bool {
        let Some(view) = &self.view else {
            return true;
        };
        let now = Instant::now();
        let images = view.images_ahead();
        for left in (images..self.images).rev() {
            self.ahead.done(now, left);
        }
        self.images = images;
        self.step = (now, view.waited());
        // One that has arrived should show at once, and not only after the next step.
        !view.has_news() && self.ahead.is_due(now, images)
    }

    /// Draws the creature under what was laid out.
    fn draw(&mut self, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let Some(view) = &mut self.view else {
            // Nothing will ever show then, and the card must not hide why.
            if self.problem.is_some() && self.app.picture_is_there(now) {
                return cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
            let next = self.app.next_change(now);
            return self.wake_at(next, window, cx);
        };
        let (frame, is_still) = self.app.frame();
        match view.improve() {
            Ok(true) => self.sharpness.reset(),
            Ok(false) => {}
            Err(error) => {
                self.view = None;
                self.problem = Some(error.to_string());
                return cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        }
        let best_check = view.is_rough().then_some(now + BEST_CHECK);
        // A picture that nobody will see would only hold up the window, and a rough one looks as
        // if something were wrong with the creature.
        if self.app.is_bare() || self.app.is_unseen() && view.is_rough() {
            let next = best_check.into_iter().chain(self.app.next_change(now));
            return self.wake_at(next.min(), window, cx);
        }
        let changed = self.app.changed().map(|studio| view.load(studio));
        if changed.is_some() {
            self.sharpness.reset();
        } else if view.has_more_come() {
            view.load(self.app.studio());
            self.sharpness.reset();
        }
        if frame.tool == Tool::Hair {
            view.expect_hair();
        }
        let more_check = view.waits_for_more().then_some(now + MORE_CHECK);
        let want = match self.app.is_unseen() {
            // It comes bit by bit, so the window goes on meanwhile.
            true => self.sharpness.begin_with(frame, view.share()),
            false => self.sharpness.settle(frame, is_still, view.share(), now),
        };
        let sent = view.sent();
        let is_behind = match view.draw(want, !self.is_behind, area, window) {
            Ok(is_behind) => is_behind,
            Err(_) if view.is_lost() => return self.start_card_again(window, cx),
            Err(error) => {
                self.view = None;
                self.problem = Some(error.to_string());
                return cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        };
        if view.sent() > sent {
            let done = Instant::now();
            let waited = view.waited().saturating_sub(self.step.1);
            let step = done.saturating_duration_since(self.step.0);
            let images = view.images_ahead();
            // This one is among them.
            self.ahead
                .sent(done, step.saturating_sub(waited), images.saturating_sub(1));
            self.images = images;
        }
        self.sharpness.held_up(now.elapsed(), now);
        if !is_behind && self.app.picture_is_there(now) {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        if let Some(shutter) = self.app.shutter() {
            view.take(frame, shutter);
        }
        let whole = self.app.desk().whole;
        let outline = self.rooms.outline().is_some();
        let outline = outline
            .then(|| view.draw_outline(whole, now, window))
            .flatten();
        let is_settled = is_still && !is_behind && changed.is_none();
        let is_settled = is_settled && !view.is_rough() && !view.waits_for_more();
        let since = match self.quiet {
            Some((last, since)) if last == frame && is_settled => since,
            _ => {
                self.quiet = Some((frame, now));
                self.sitting = None;
                now
            }
        };
        let portrait = self.app.portrait_after().map(|wait| since + wait);
        let portrait = match portrait {
            Some(at) if now >= at && is_settled => {
                self.sitting = self.sitting.or_else(|| self.app.sit());
                match self.sitting.map(|sitting| view.portray(sitting)) {
                    Some(Some(plate)) => {
                        self.sitting = None;
                        self.app.hang(plate);
                        None
                    }
                    Some(None) => Some(now),
                    None => None,
                }
            }
            portrait => portrait,
        };
        // The panels were laid out before the creature was measured anew.
        let again = (is_behind || self.is_behind || changed.is_some()).then_some(now);
        let next = again
            .into_iter()
            .chain(self.sharpness.sharpens_at())
            .chain(more_check)
            .chain(best_check)
            .chain(outline)
            .chain(portrait)
            .chain(self.app.next_change(now))
            .min();
        self.wake_at(next, window, cx);
        let marks = marks(
            &self.app.desk(),
            window.scale_factor(),
            window.is_window_hovered() && self.shows_creature_at(window.mouse_position()),
        );
        // What sticks out would lie over the panels.
        let mask = Some(ContentMask { bounds: area });
        window.with_content_mask(mask, |window| paint(&marks, area.origin, window, cx));
        let at = window.mouse_position();
        let is_making = self.app.desk().cursor == CursorIcon::Copy;
        if LACKS_PLUS && is_making && window.is_window_hovered() && self.shows_creature_at(at) {
            plus(at, window);
        }
        self.app.drawn();
        if self.view.as_ref().is_some_and(View::is_lost) {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }

    fn shows_creature_at(&self, at: gpui::Point<Pixels>) -> bool {
        self.rooms.shows_creature_at([at.x, at.y].map(f32::from))
    }

    /// In pixels of the creature's place, which is what the app counts in.
    fn place(&self, at: gpui::Point<Pixels>, window: &Window) -> Point {
        let [left, top, ..] = self.rooms.view();
        let scale = f64::from(window.scale_factor());
        Point::new(
            (f64::from(at.x) - f64::from(left)) * scale,
            (f64::from(at.y) - f64::from(top)) * scale,
        )
    }

    fn wake_at(&mut self, at: Option<Instant>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = at else {
            self.alarm = None;
            return;
        };
        let wait = at.saturating_duration_since(Instant::now());
        if wait < Duration::from_millis(1) {
            self.alarm = None;
            return cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        if self.alarm.as_ref().is_some_and(|(set, _)| *set == at) {
            return;
        }
        let timer = cx.background_executor().timer(wait);
        let ring = cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        });
        self.alarm = Some((at, ring));
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(button) = button(event.button) else {
            return;
        };
        self.leave_field(window, cx);
        self.keep_note(window, cx);
        self.path.start();
        self.feel_pen();
        self.app.set_modifiers(modifiers(event.modifiers));
        self.app.set_panels(false, false);
        self.app.moved(self.place(event.position, window));
        self.app.button(button, true);
        self.follow(window, cx);
        cx.notify();
    }

    /// Tells the app how hard a pen presses, if it is one that moves the mouse.
    fn feel_pen(&mut self) {
        let touch = self.pen.as_ref().and_then(Pen::touch);
        self.app.set_pen(touch.map(|touch| hand::Pen {
            pressure: Some(touch.pressure),
            is_eraser: touch.is_eraser,
        }));
    }

    fn released(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(button) = button(event.button) else {
            return;
        };
        // They can mean something else than what is printed on them.
        self.app.set_modifiers(modifiers(event.modifiers));
        if self.drop_slider(window, cx)
            || self.drop_color(window, cx)
            || self.drop_ball(window, cx)
            || self.drop_stack(event.position, cx)
            || self.drop_time(self.app.desk().held.alt, window, cx)
        {
            return;
        }
        self.path.stop();
        self.app.set_modifiers(modifiers(event.modifiers));
        self.app.button(button, false);
        self.follow(window, cx);
        cx.notify();
    }

    /// Remembers the file that is held over the window.
    ///
    /// GPUI's own `on_drop` misses files if the last thing before was a key.
    fn hold(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = event.drag(cx).paths();
        let is_creature = |path: &&PathBuf| {
            path.extension()
                .is_some_and(|end| end.eq_ignore_ascii_case("flesh"))
        };
        // If there is none, the app says what is wrong with the first.
        self.held = paths.iter().find(is_creature).or(paths.first()).cloned();
        cx.notify();
    }

    /// Opens the file that was held over the window, if there is one.
    fn land(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It can have left the window since.
        let held = self.held.take().filter(|_| cx.has_active_drag());
        let Some(path) = held else {
            return;
        };
        cx.stop_active_drag(window);
        cx.stop_propagation();
        self.app.drop_file(path);
        self.follow(window, cx);
        cx.notify();
    }

    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.pull_slider(event.position, window, cx)
            || self.pull_color(event.position, window, cx)
            || self.pull_ball(event.position, window, cx)
            || self.pull_stack(event.position, window, cx)
            || self.pull_time(event.position, window, cx)
        {
            return;
        }
        self.app.set_modifiers(modifiers(event.modifiers));
        let is_typing = self.search.is_some()
            || self.note.is_some()
            || self.is_typing_time()
            || self.preferences.is_some()
            || self.side.is_typing(window, cx);
        let is_covered = is_typing || !self.shows_creature_at(event.position);
        self.app.set_panels(is_covered, is_typing);
        self.feel_pen();
        let [left, top, ..] = self
            .rooms
            .view()
            .map(|at| f64::from(at * window.scale_factor()));
        for missed in self.path.missed(window) {
            self.app.moved(Point::new(missed.x - left, missed.y - top));
        }
        self.app.moved(self.place(event.position, window));
        self.follow(window, cx);
        cx.notify();
    }

    fn typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.app.set_modifiers(modifiers(event.keystroke.modifiers));
        #[cfg(target_os = "macos")]
        if event.keystroke.modifiers.platform
            && event.keystroke.key == "h"
            && self.preferences.is_none()
            && !key(&event.keystroke).is_some_and(|key| {
                self.app
                    .has_own_key(&key, modifiers(event.keystroke.modifiers))
            })
        {
            return cx.hide();
        }
        let down = modifiers(event.keystroke.modifiers);
        if self.preferences_key(key(&event.keystroke), down, window, cx) {
            return;
        }
        if self.shows_about {
            if matches!(event.keystroke.key.as_str(), "escape" | "enter") {
                self.shows_about = false;
                cx.notify();
            }
            return;
        }
        if event.keystroke.key == "escape" && self.side.open_layer.take().is_some() {
            return cx.notify();
        }
        if self.time.shows_moves && event.keystroke.key == "escape" {
            self.time.shows_moves = false;
            return cx.notify();
        }
        if self.menu_key(&event.keystroke.key, window, cx) {
            return;
        }
        // Letters go into the field and are no keys for tools then.
        if self.note.is_some() || self.is_typing_time() || self.side.is_typing(window, cx) {
            self.app.set_panels(true, true);
        }
        if let Some(key) = key(&event.keystroke)
            && !(event.is_held && self.app.ignores_repeats(&key))
        {
            let had_note = self.note.is_some();
            self.app.key(key);
            self.follow(window, cx);
            if self.note.is_some() && !had_note {
                // The letter that opens the field does not go into it.
                cx.stop_propagation();
            }
        }
    }

    fn untyped(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = key(&event.keystroke) {
            self.app.key_up(&key);
            self.follow(window, cx);
        }
    }

    pub fn rooms_now(&self) -> &Rooms {
        &self.rooms
    }

    pub fn outline_image(&self) -> Option<Arc<gpui::RenderImage>> {
        self.view.as_ref().and_then(View::outline)
    }

    pub fn shows_side(&self) -> bool {
        self.rooms.side > 0.0
    }

    pub fn turn_side(&mut self) {
        self.folds.side = Some(self.shows_side());
    }

    pub fn show_side(&mut self) {
        self.folds.side = Some(false);
    }

    fn top(&self, rooms: &Rooms, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let desk = self.app.desk();
        let press = |label: &'static str, why: Option<&'static str>, action: Action| match why {
            None => look::button(label, false).child(label).on_click(
                cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)),
            ),
            Some(why) => look::dead_button(label, why).child(label),
        };
        let undo = (!desk.can_undo).then_some("There is nothing to undo");
        let redo = (!desk.can_redo).then_some("There is nothing to redo");
        let save = match desk.saved {
            Saved::Never => Some("The demo arm cannot be saved"),
            Saved::Yes => Some("Everything is saved"),
            Saved::No | Saved::New | Saved::Failed(_) => None,
        };
        let buttons = [
            press("Save", save, Action::Save),
            press("Undo", undo, Action::Undo),
            press("Redo", redo, Action::Redo),
        ];
        let (state, color, more) = match desk.saved {
            Saved::Yes => ("", DIM, "Everything is on disk"),
            Saved::No => ("not saved", ALARM, "There are changes that only exist here"),
            Saved::New => ("new", DIM, "It gets a file when you save it"),
            Saved::Never => (
                "just for play",
                DIM,
                "Nothing you do to the sample arm is saved",
            ),
            Saved::Failed(why) => ("could not be saved", ALARM, why),
        };
        let state = div().flex_none().text_color(tint(color)).child(state);
        let name = div().id("name").flex().min_w_0().gap_2();
        let name = name.child(div().min_w_0().truncate().child(desk.name.to_owned()));
        let name = look::with_tip(name.child(state), more.to_owned());
        let missing = (!desk.notices.is_empty()).then(|| {
            let count = match desk.notices.len() {
                1 => "1 thing is missing".to_owned(),
                count => format!("{count} things are missing"),
            };
            let count = div().id("missing").min_w_0().truncate().child(count);
            look::with_tip(count.text_color(tint(OUT)), desk.notices.join("\n"))
        });
        let is_open = rooms.side > 0.0;
        // While it goes on, nobody should forget it, however small the window is.
        let records = desk.records;
        let label = match records {
            None => "Record".to_owned(),
            Some(_) if !rooms.has_all_menus => "Stop".to_owned(),
            Some(0) => "Stop recording".to_owned(),
            Some(1) => "Stop recording, 1 mark".to_owned(),
            Some(n) => format!("Stop recording, {n} marks"),
        };
        let record = (records.is_some() || rooms.window[0] >= 1040.0).then(|| {
            look::button("record", records.is_some())
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.act(Action::Record(records.is_none()), window, cx);
                }))
        });
        // Without a creature there is nothing to save, and nothing with a name or settings.
        let is_there = !self.app.is_bare();
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(rooms.top))
            .occlude()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(8.0))
            .bg(tint(DEEP))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_menu(cx)),
            )
            .child(div().flex().flex_none().children(self.menu_bar(rooms, cx)))
            .children(buttons.into_iter().filter(|_| is_there))
            .child(self.find_box(rooms, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .justify_center()
                    .gap_4()
                    .children(is_there.then_some(name))
                    .children(missing),
            )
            .children(record)
            .children(is_there.then(|| {
                look::with_tip(
                    look::button("prefabs", false).child("Prefabs").on_click(
                        cx.listener(|this, _, window, cx| this.act(Action::Choose, window, cx)),
                    ),
                    match desk.choices {
                        None => "Ready bodies and parts, and your own creatures",
                        Some(_) => "",
                    },
                )
            }))
            .children(is_there.then(|| {
                look::button("side", false)
                    .child(if is_open { "Hide settings" } else { "Settings" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.folds.side = Some(is_open);
                        cx.notify();
                    }))
            }))
    }

    /// What has to be answered before anything else, if there is something.
    fn question(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let desk = self.app.desk();
        if let Some(opening) = &desk.opening
            && !desk.asks_to_save
        {
            return Some(self.opening(opening, cx));
        }
        if desk.asks_to_save {
            let answers = [
                ("Save", OXBLOOD, Action::Save),
                ("Don't save", RAISED, Action::Discard),
                ("Keep working", RAISED, Action::KeepWorking),
            ];
            return Some(ask(
                format!("Save {} first?", desk.name),
                "What you did since you last saved is gone otherwise.".into(),
                div().flex().flex_wrap().gap_2().children(
                    answers
                        .map(|(text, color, action)| self.choice(text.into(), color, action, cx)),
                ),
            ));
        }
        if desk.asks_which {
            let answers = [
                ("Take the file's", OXBLOOD, Action::TakeTheirs),
                ("Keep mine", RAISED, Action::KeepMine),
                ("Decide later", RAISED, Action::DecideLater),
            ];
            return Some(ask(
                format!("Which {} do you want?", desk.name),
                WHICH.into(),
                div().flex().flex_wrap().gap_2().children(
                    answers
                        .map(|(text, color, action)| self.choice(text.into(), color, action, cx)),
                ),
            ));
        }
        let with_rest = |what: &str| match desk.stays_behind {
            Some(rest) => format!("{what} {rest}"),
            None => what.to_owned(),
        };
        if let Some(order) = desk.order {
            let sizes = [
                (NORMAL, "4K, for most creatures"),
                (HERO, "8K hero, for close-ups"),
                (SMALLER[0], "2K"),
                (SMALLER[1], "1K"),
            ];
            let sizes = sizes.map(|(side, text)| {
                let color = if side == order.side { OXBLOOD } else { PANEL };
                self.choice(
                    text.into(),
                    color,
                    Action::SetExport(Parcel { side, ..order }),
                    cx,
                )
            });
            return Some(self.asking(
                order.title(),
                with_rest(TEXTURES),
                vec![sizes.into()],
                [
                    ("Export", Action::Export(true)),
                    ("Keep working", Action::Export(false)),
                ],
                cx,
            ));
        }
        if let Some(print) = desk.print {
            let sizes = [75.0, 100.0, 150.0, 200.0].map(|size| {
                let color = if size == print.size { OXBLOOD } else { PANEL };
                let text = format!("{size:.0} mm");
                self.choice(
                    text.into(),
                    color,
                    Action::SetPrint(Print { size, ..print }),
                    cx,
                )
            });
            let walls = [
                (Some(Print::WALL), "Hollow, with drain holes"),
                (None, "Solid"),
            ];
            let walls = walls.map(|(wall, text)| {
                let color = if wall.is_some() == print.wall.is_some() {
                    OXBLOOD
                } else {
                    PANEL
                };
                self.choice(
                    text.into(),
                    color,
                    Action::SetPrint(Print { wall, ..print }),
                    cx,
                )
            });
            let pieces = [
                (None, "In one piece".to_owned()),
                (
                    Some(print.most.unwrap_or(Print::MOST)),
                    format!(
                        "Pieces with pegs, up to {:.0} mm",
                        print.most.unwrap_or(Print::MOST)
                    ),
                ),
            ];
            let pieces = pieces.map(|(most, text)| {
                let color = if most.is_some() == print.most.is_some() {
                    OXBLOOD
                } else {
                    PANEL
                };
                self.choice(
                    text.into(),
                    color,
                    Action::SetPrint(Print { most, ..print }),
                    cx,
                )
            });
            return Some(self.asking(
                "Print it in resin",
                with_rest(
                    "Closed and solid, in the pose it is in now, this long on its longest side. \
                     Supports are up to your slicer.",
                ),
                vec![sizes.into(), walls.into(), pieces.into()],
                [
                    ("Save .stl", Action::Print(true)),
                    ("Keep working", Action::Print(false)),
                ],
                cx,
            ));
        }
        if let Some(leftover) = self.app.leftover() {
            let answers = [
                ("Bring it back", OXBLOOD, Answer::BringBack),
                ("Throw it away", RAISED, Answer::ThrowAway),
                ("Ask me later", RAISED, Answer::Later),
            ];
            let answers = answers.map(|(text, color, answer)| {
                button_like(text.into(), color).on_click(
                    cx.listener(move |this, _, window, cx| this.recover(answer, window, cx)),
                )
            });
            return Some(ask(
                format!("Bring back {}?", shelf::name(&leftover.work.path)),
                format!(
                    "Flesh Carver stopped before you saved. This is your work from {}.",
                    leftover.ago()
                ),
                div().flex().flex_wrap().gap_2().children(answers),
            ));
        }
        if let Some(group) = flesh_viewport::plain::printing(&desk) {
            let settings = group.settings.iter().enumerate().map(|(i, setting)| {
                self.setting(&format!("print {i}"), &group, setting, &desk, cx)
            });
            let settings: Vec<_> = settings.collect();
            let answers = [
                ("Save .stl", OXBLOOD, Action::Print(true)),
                ("Keep working", RAISED, Action::Print(false)),
            ];
            let answers =
                answers.map(|(text, color, action)| self.choice(text.into(), color, action, cx));
            return Some(ask(
                group.title.clone(),
                with_rest(
                    "One closed solid in the pose it is in now. Supports are up to your slicer.",
                ),
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .pt_2()
                    .children(settings)
                    .child(div().flex().flex_wrap().gap_2().children(answers)),
            ));
        }
        if self.app.is_opening() {
            // Too short for words, but nothing can be done with the creature from before.
            return Some(div().absolute().inset_0().occlude().into_any_element());
        }
        desk.choices?;
        Some(self.start(&desk, cx))
    }

    /// Says that a creature is on its way, and how far it is.
    fn opening(&self, opening: &Opening<'_>, cx: &mut Context<Self>) -> AnyElement {
        // The first start after an update can take the graphics card much longer than all else.
        let is_waiting = self.view.as_ref().is_none_or(View::is_rough);
        let what = match opening.can_stop {
            false if is_waiting => {
                "Getting the graphics card ready. Only the first start after an update takes long."
                    .to_owned()
            }
            _ => opening.what.clone(),
        };
        let stop = opening
            .can_stop
            .then(|| self.choice("Cancel".into(), RAISED, Action::StopOpening, cx));
        let logo = gpui::img(self.icon.clone()).size(px(128.0));
        let all = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(logo)
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_2xl()
                    .line_height(px(34.0))
                    .child(format!("Opening {}", opening.name)),
            )
            .child(div().text_center().text_color(tint(DIM)).child(what))
            // Its place stays, so that nothing jumps.
            .child(div().h(px(38.0)).children(stop));
        over_all().child(plate(420.0).child(all)).into_any_element()
    }

    /// A question with rows of choices, and what to do with them.
    fn asking<T: IntoElement>(
        &self,
        title: &'static str,
        more: String,
        rows: Vec<Vec<T>>,
        answers: [(&'static str, Action); 2],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = rows.into_iter();
        let rows = rows.map(|row| div().flex().flex_wrap().gap_2().children(row));
        let [(yes, does), (no, stops)] = answers;
        let answers = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(self.choice(yes.into(), OXBLOOD, does, cx))
            .child(self.choice(no.into(), RAISED, stops, cx));
        let all = div()
            .flex()
            .flex_col()
            .gap_4()
            .children(rows)
            .child(answers);
        ask(title.into(), more, all)
    }

    fn choice(
        &self,
        text: gpui::SharedString,
        color: Color,
        action: Action,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        button_like(text, color)
            .on_click(cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)))
    }

    /// What there is to say over the creature. With the first card or the prefabs in front of
    /// that, the line at the bottom says it.
    fn message(&self) -> Option<String> {
        let desk = self.app.desk();
        let message = desk.message.filter(|_| desk.choices.is_none());
        message.map(str::to_owned)
    }
}

/// Gets the view ready while the window already shows.
fn warm_up(copies: bool, window: &mut Window, cx: &mut Context<Shell>) {
    #[cfg(target_os = "macos")]
    if !copies {
        let (place, instance, surface) = match Place::new(window, cx) {
            Ok(place) => place,
            Err(error) => {
                let problem = Err(error.to_string());
                return cx.on_next_frame(window, |this, _, cx| this.arrive(problem, cx));
            }
        };
        let ready = cx.background_spawn(async move {
            live::engine(&instance, surface).map_err(|error| error.to_string())
        });
        return cx
            .spawn(async move |this, cx| {
                let view = ready
                    .await
                    .map(|(engine, canvas)| View::Live(Box::new(Live::new(place, engine, canvas))));
                let _ = this.update(cx, |this, cx| this.arrive(view, cx));
            })
            .detach();
    }
    let _ = (copies, window);
    let ready = cx.background_spawn(async { Copied::engine().map_err(|error| error.to_string()) });
    cx.spawn(async move |this, cx| {
        let view = ready.await;
        let view = view.map(|engine| View::Copied(Box::new(Copied::new(engine))));
        let _ = this.update(cx, |this, cx| this.arrive(view, cx));
    })
    .detach();
}

fn button_like(text: gpui::SharedString, color: Color) -> gpui::Stateful<gpui::Div> {
    div()
        .id(text.clone())
        .flex_none()
        .px_4()
        .py_2()
        .rounded_lg()
        .border_1()
        .border_color(tint(EDGE))
        .bg(tint(color))
        .hover(|style| style.border_color(tint(DIM)))
        .cursor_pointer()
        .child(text)
}

/// A question with its answers.
fn ask(title: String, told: String, answers: impl IntoElement) -> AnyElement {
    card(title, told, 420.0, answers).into_any_element()
}

/// Lies over everything, so that nothing else can be reached before it is answered.
pub fn card(title: String, told: String, width: f32, answers: impl IntoElement) -> gpui::Div {
    let told = (!told.is_empty()).then(|| div().flex_none().text_color(tint(DIM)).child(told));
    over_all().child(
        plate(width)
            .child(div().flex_none().text_2xl().child(title))
            .children(told)
            .child(answers),
    )
}

/// Keeps everything under it out of reach, and has room for something in its middle.
fn over_all() -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .bg(rgba(0x00000080))
}

/// What the words of a card are on.
fn plate(width: f32) -> gpui::Div {
    div()
        .w(px(width))
        // A click on it is not one beside it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .max_w_full()
        .max_h_full()
        .flex()
        .flex_col()
        .gap_2()
        .p_6()
        .rounded_xl()
        .border_1()
        .border_color(tint(EDGE))
        .bg(tint(PANEL))
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.go_on(window, cx);
        let shell = cx.entity();
        let creature = canvas(
            |_, _, _| {},
            move |area, _, window, cx| {
                shell.update(cx, |this, cx| this.draw(area, window, cx));
                // A drag goes on over the panels and outside the window.
                let moves = shell.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() {
                        moves.update(cx, |this, cx| this.moved(event, window, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() {
                        shell.update(cx, |this, cx| this.land(window, cx));
                    } else {
                        shell.update(cx, |this, cx| this.released(event, window, cx));
                    }
                });
            },
        );
        let hand = div()
            .id("hand")
            .absolute()
            .inset_0()
            // The creature's own view would keep the mouse to itself.
            .occlude()
            .cursor(cursor(self.app.desk().cursor))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::pressed))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::pressed))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                this.app.set_modifiers(modifiers(event.modifiers));
                this.app.wheel(match event.delta {
                    ScrollDelta::Lines(by) => wheel::turned([by.x, by.y]),
                    // GPUI counts points, and the app wants pixels.
                    ScrollDelta::Pixels(by) => {
                        [by.x, by.y].map(|by| f32::from(by) * window.scale_factor() * 0.003)
                    }
                });
                this.follow(window, cx);
                cx.notify();
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, window, cx| {
                this.app.pinch(event.delta);
                this.follow(window, cx);
                cx.notify();
            }));
        // Something else than what the artist wants to see is on the table.
        let is_rough = self.view.as_ref().is_some_and(View::is_rough);
        let is_hidden = self.app.hides_creature() || is_rough && self.app.desk().choices.is_some();
        // All of the window is one empty table as long as there is no creature.
        let is_there = !self.app.is_bare();
        let behind = if is_there { PANEL } else { DEEP };
        let cover = is_hidden.then(|| div().absolute().inset_0().bg(tint(behind)));
        let waiting = self.view.is_none().then(|| {
            let (text, color) = match &self.problem {
                Some(problem) => (format!("The creature cannot be drawn: {problem}"), ALARM),
                None if !self.losses.is_empty() => (
                    "The graphics card gave up. Starting it again, your creature is safe.".into(),
                    DIM,
                ),
                None => (
                    "Getting the graphics card ready. The first time can take a minute.".into(),
                    DIM,
                ),
            };
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .bg(tint(PANEL))
                .text_color(tint(color))
                .child(div().max_w_full().text_center().child(text))
        });
        let bubble = |color: Color| {
            div()
                .max_w_full()
                .px_3()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(tint(EDGE))
                .bg(tint(PANEL))
                .text_color(tint(color))
        };
        // The card says what it waits for.
        let awaited = self
            .view
            .as_ref()
            .filter(|_| !self.app.is_opening() && !self.app.is_bare());
        let awaited = awaited.and_then(View::awaits);
        // Where the eyes are, and not only in the line at the bottom.
        let told = self.message().map(|told| bubble(BONE).child(told));
        let says = div()
            .absolute()
            .bottom_2()
            .left_2()
            .right_2()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .children(told)
            .children(awaited.map(|awaited| bubble(DIM).child(awaited)));
        if !cx.has_active_drag() {
            self.held = None;
        }
        // Files can be dropped anywhere, so this is over everything else. It lets the mouse
        // through, and shows only while a file is held over the window.
        let landing = div()
            .id("landing")
            .absolute()
            .inset_2()
            .opacity(if self.held.is_some() { 1.0 } else { 0.0 })
            .on_drag_move(cx.listener(Self::hold))
            .flex()
            .items_center()
            .justify_center()
            .rounded_xl()
            .border_2()
            .border_color(tint(OUT))
            .bg(tint(PANEL.faded(0.6)))
            .text_2xl()
            .child("Let go to open it");
        let [left, top, width, height] = self.rooms.view().map(px);
        let place = move |place: gpui::Div| place.absolute().left(left).top(top).w(width).h(height);
        let rooms = self.rooms;
        div()
            .relative()
            .size_full()
            .bg(tint(DEEP))
            .font_family(FONT)
            .text_size(px(14.0))
            .line_height(px(19.0))
            .track_focus(&self.focus)
            .text_color(tint(BONE))
            .on_key_down(cx.listener(Self::typed))
            .on_key_up(cx.listener(Self::untyped))
            .on_modifiers_changed(
                cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                    let down = modifiers(event.modifiers);
                    this.app.set_modifiers(down);
                    this.preferences_held(down, window, cx);
                    cx.notify();
                }),
            )
            .child(
                place(div())
                    .children(self.view.as_ref().and_then(View::element))
                    .child(creature.absolute().size_full())
                    .children(cover)
                    .children(waiting)
                    .child(hand),
            )
            .children(
                is_there
                    .then(|| self.over(&rooms, cx))
                    .into_iter()
                    .flatten(),
            )
            .child(place(div()).child(says))
            .children((is_there && rooms.tools > 0.0).then(|| self.tool_bar(&rooms, cx)))
            .children((is_there && rooms.side > 0.0).then(|| self.side(&rooms, window, cx)))
            .children(is_there.then(|| self.timeline(&rooms, cx)).flatten())
            .children(is_there.then(|| self.status(&rooms, window, cx)))
            .children(is_there.then(|| self.help_card(&rooms, cx)).flatten())
            .children(self.moves(&rooms, cx))
            .children(self.layer_menu(&rooms, cx))
            .children(self.behind_menu(cx))
            .child(self.top(&rooms, cx))
            .children(self.question(cx))
            .children(self.show_note(cx))
            .children(self.show_search(window, cx))
            .children(self.show_preferences(window, cx))
            .children(self.about(cx))
            .child(landing)
    }
}

fn button(button: MouseButton) -> Option<hand::MouseButton> {
    match button {
        MouseButton::Left => Some(hand::MouseButton::Left),
        MouseButton::Right => Some(hand::MouseButton::Right),
        MouseButton::Middle => Some(hand::MouseButton::Middle),
        _ => None,
    }
}

fn modifiers(held: gpui::Modifiers) -> hand::Modifiers {
    hand::Modifiers {
        shift: held.shift,
        control: held.control,
        alt: held.alt,
        logo: held.platform,
    }
}

/// The key, if it means something to the app.
fn key(stroke: &Keystroke) -> Option<Key> {
    Some(match stroke.key.as_str() {
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "space" => Key::Space,
        "delete" => Key::Delete,
        "backspace" => Key::Backspace,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "f1" => Key::F1,
        key if keymap::is_known(key) => Key::Other(key.to_owned()),
        key => {
            let held = stroke.modifiers;
            let is_shortcut = held.control || held.platform || held.alt;
            match &stroke.key_char {
                Some(typed) if !is_shortcut => Key::Character(typed.clone()),
                // With these held, GPUI names the key and not what it types.
                _ if key.chars().count() != 1 => return None,
                _ if held.shift => Key::Character(key.to_uppercase()),
                _ => Key::Character(key.to_owned()),
            }
        }
    })
}

/// Whether the system has no pointer with a plus. GPUI shows a plain arrow on Windows then.
const LACKS_PLUS: bool = cfg!(windows);

/// The plus beside the pointer that says that a drag makes something new.
fn plus(at: gpui::Point<Pixels>, window: &mut Window) {
    let middle = at + gpui::point(px(18.0), px(20.0));
    for (long, thick, color) in [(13.0, 5.0, DEEP), (11.0, 2.0, BONE)] {
        for [wide, high] in [[long, thick], [thick, long]] {
            let corner = middle - gpui::point(px(0.5 * wide), px(0.5 * high));
            let bar = Bounds::new(corner, gpui::size(px(wide), px(high)));
            window.paint_quad(gpui::fill(bar, tint(color)));
        }
    }
}

/// GPUI has no pointer for moving things, and Windows has no open hand either. So a hand means
/// that there is something to take hold of, and an arrow that a drag turns the view.
fn cursor(icon: CursorIcon) -> CursorStyle {
    match icon {
        CursorIcon::Default | CursorIcon::Grab => CursorStyle::Arrow,
        CursorIcon::Copy => CursorStyle::DragCopy,
        CursorIcon::Alias => CursorStyle::DragLink,
        CursorIcon::Crosshair => CursorStyle::Crosshair,
        CursorIcon::Move if cfg!(windows) => CursorStyle::PointingHand,
        CursorIcon::Move => CursorStyle::OpenHand,
        CursorIcon::Grabbing => CursorStyle::ClosedHand,
        CursorIcon::NotAllowed => CursorStyle::OperationNotAllowed,
        CursorIcon::PointingHand => CursorStyle::PointingHand,
        CursorIcon::ResizeHorizontal => CursorStyle::ResizeLeftRight,
        CursorIcon::ResizeVertical => CursorStyle::ResizeUpDown,
        CursorIcon::ResizeNwSe => CursorStyle::ResizeUpLeftDownRight,
    }
}
