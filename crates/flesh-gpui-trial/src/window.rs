//! The window: the creature, and a few GPUI controls that float over it.

use std::{
    error::Error,
    path::{Path, PathBuf},
    process::ExitCode,
    rc::Rc,
    time::{Duration, Instant},
};

use flesh_creature::Document;
use flesh_viewport::{Frame, Ground, OrbitCamera, Studio, Tool, clawed_arm};
use gpui::{
    App, Bounds, Context, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollDelta, ScrollHandle, Window, WindowBounds, WindowOptions, canvas, div,
    prelude::*, px, rgb, rgba, size,
};

#[cfg(target_os = "macos")]
use crate::{check, live::Live};
use crate::{copied::Copied, pen::Pen, timing::Timing};

const USAGE: &str = "\
Usage: flesh-gpui-trial [CREATURE.flesh] [--measure SECONDS] [--moving PART]
                        [--check FOLDER] [--copy] [--size WxH]

Drag to orbit, drag with the right button to pan, scroll or pinch to zoom.
--measure turns the creature by itself for a while, prints how smooth it was, and quits.
--moving draws at this part of the resolution while things move. Otherwise it is
as sharp as the graphics card can keep up with.
--check drags the creature and the slider by itself, saves pictures, and quits.
--copy shows the creature the way Windows has to, through memory.";

/// How fast the creature turns by itself, in window heights a second.
const SPIN: f32 = 0.15;

pub fn main() -> ExitCode {
    let mut creature = None;
    let mut measure = None;
    let mut sharpness = None;
    let mut check_into = None;
    let mut window_size: [f32; 2] = [1280.0, 800.0];
    let mut copies = cfg!(not(target_os = "macos"));
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--measure" => match args.next().and_then(|text| text.parse().ok()) {
                Some(seconds) => measure = Some(Duration::from_secs(seconds)),
                None => return complain("--measure needs a number of seconds"),
            },
            "--size" => {
                let sides = args.next().and_then(|text| {
                    let (width, height) = text.split_once('x')?;
                    Some([width.parse().ok()?, height.parse().ok()?])
                });
                match sides {
                    Some(sides) => window_size = sides,
                    None => return complain("--size needs WIDTHxHEIGHT"),
                }
            }
            "--copy" => copies = true,
            "--check" => match args.next() {
                Some(folder) => check_into = Some(PathBuf::from(folder)),
                None => return complain("--check needs a folder for its pictures"),
            },
            "--moving" => match args.next().and_then(|text| text.parse::<f32>().ok()) {
                Some(part) if (0.1..=1.0).contains(&part) => sharpness = Some(part),
                _ => return complain("--moving needs a part of the resolution, from 0.1 to 1"),
            },
            _ if arg.starts_with('-') || creature.is_some() => return complain(USAGE),
            _ => creature = Some(PathBuf::from(arg)),
        }
    }
    let studio = match open(creature.as_deref()) {
        Ok(studio) => studio,
        Err(error) => return complain(&error.to_string()),
    };
    let platform = match platform() {
        Ok(platform) => platform,
        Err(error) => return complain(&error.to_string()),
    };
    gpui::Application::with_platform(platform).run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(window_size[0]), px(window_size[1])), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // Otherwise a measurement behind another window only sees half the frames.
            inactive_frame_interval: None,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title("FleshCarver in GPUI (trial)");
            let live = Picture::new(&studio, copies, window, cx)
                .expect("the creature needs somewhere to draw");
            let pen = Pen::listen(window);
            cx.new(|_| Trial::new(studio, live, pen, measure, sharpness))
        });
        cx.spawn(async move |cx| {
            let window = match opened.await {
                Ok(window) => window,
                Err(error) => {
                    eprintln!("flesh-gpui-trial: {error}");
                    return cx.update(|cx| cx.quit());
                }
            };
            #[cfg(not(target_os = "macos"))]
            let _ = (window, check_into);
            #[cfg(target_os = "macos")]
            if let Some(folder) = check_into {
                rehearse(window, &folder, cx).await;
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
    ExitCode::SUCCESS
}

#[cfg(target_os = "macos")]
/// Drags the creature, then the slider, and tells what came of it.
async fn rehearse(window: gpui::WindowHandle<Trial>, folder: &Path, cx: &mut gpui::AsyncApp) {
    let wait = |cx: &gpui::AsyncApp| cx.background_executor().timer(Duration::from_millis(1200));
    let state = |cx: &mut gpui::AsyncApp| {
        window.update(cx, |this, window, _| {
            let (bar, room) = (this.tools.bounds(), window.viewport_size());
            println!(
                "window {:?}, tools to {:?}, {:?} more by scrolling",
                room,
                bar.bottom(),
                this.tools.max_offset().y
            );
            println!("yaw {:.2}, fat {:.2}", this.camera.yaw, this.studio.fat());
            let left = this.slider.origin + gpui::point(px(110.0), px(10.0));
            [left.x, left.y].map(f64::from)
        })
    };
    wait(cx).await;
    for pressure in [Some(0.25), Some(0.8), None] {
        let was_sent = check::pen(pressure).is_some();
        wait(cx).await;
        let heard = window.update(cx, |this, _, _| this.pen.as_ref().and_then(Pen::touch));
        println!("pen {pressure:?}: sent {was_sent}, heard {heard:?}");
    }
    let Ok(middle) = state(cx) else { return };
    let right = [middle[0] + 90.0, middle[1]];
    for (name, drag) in [
        ("start", None),
        ("orbit", Some(([640.0, 300.0], [900.0, 340.0]))),
        ("fat", Some((middle, right))),
    ] {
        if let Some((from, to)) = drag {
            check::drag(from, to);
            wait(cx).await;
        }
        let path = folder.join(format!("{name}.png"));
        let saved = check::picture(&path).is_some();
        println!("{name}: picture {}", if saved { "saved" } else { "failed" });
        let _ = state(cx);
    }
}

fn platform() -> Result<Rc<dyn gpui::Platform>, Box<dyn Error>> {
    #[cfg(target_os = "macos")]
    let platform = gpui_platform_macos::MacPlatform::new(false);
    #[cfg(target_os = "windows")]
    let platform = gpui_platform_windows::WindowsPlatform::new(false)?;
    Ok(Rc::new(platform))
}

/// The two ways to show the creature.
enum Picture {
    /// Straight from the graphics device, which GPUI can only do on a Mac so far.
    #[cfg(target_os = "macos")]
    Native(Box<Live>),
    Copied(Box<Copied>),
}

impl Picture {
    fn new(
        studio: &Studio,
        copies: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self, Box<dyn Error>> {
        #[cfg(target_os = "macos")]
        if !copies {
            return Ok(Self::Native(Box::new(Live::new(studio, window, cx)?)));
        }
        let _ = (copies, window, cx);
        Ok(Self::Copied(Box::new(Copied::new(studio)?)))
    }

    fn load(&mut self, studio: &Studio) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Native(live) => live.load(studio),
            Self::Copied(copied) => copied.load(studio),
        }
    }

    fn share(&self) -> f32 {
        match self {
            #[cfg(target_os = "macos")]
            Self::Native(live) => live.share(),
            Self::Copied(copied) => copied.share(),
        }
    }

    fn element(&self) -> Option<gpui::NativeView> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Native(live) => Some(live.element.clone()),
            Self::Copied(_) => None,
        }
    }
}

fn complain(problem: &str) -> ExitCode {
    eprintln!("{problem}");
    ExitCode::from(2)
}

fn open(creature: Option<&Path>) -> Result<Studio, Box<dyn Error>> {
    let Some(path) = creature else {
        return Ok(Studio::new(clawed_arm()));
    };
    Studio::open(Document::open(path)?).ok_or_else(|| "there is nothing to draw yet".into())
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Orbit,
    Pan,
    Fat,
}

struct Trial {
    studio: Studio,
    live: Picture,
    pen: Option<Pen>,
    ground: Ground,
    camera: OrbitCamera,
    show_bones: bool,
    moving_sharpness: Option<f32>,
    drag: Option<Drag>,
    cursor: Point<Pixels>,
    /// Where the creature and the slider were last laid out.
    area: Bounds<Pixels>,
    slider: Bounds<Pixels>,
    tool: Tool,
    /// Knows how much of the tools shows, and how far they scroll.
    tools: ScrollHandle,
    spinning: Option<Instant>,
    /// When to stop and print how it went.
    until: Option<(Instant, Duration)>,
    timing: Timing,
}

impl Trial {
    fn new(
        studio: Studio,
        live: Picture,
        pen: Option<Pen>,
        measure: Option<Duration>,
        moving_sharpness: Option<f32>,
    ) -> Self {
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.zoom(-0.25);
        let now = Instant::now();
        Self {
            ground: Ground::under(studio.flesh()),
            studio,
            live,
            pen,
            camera,
            show_bones: false,
            moving_sharpness,
            drag: None,
            cursor: Point::default(),
            area: Bounds::default(),
            slider: Bounds::default(),
            tool: Tool::default(),
            tools: ScrollHandle::new(),
            spinning: measure.map(|_| now),
            until: measure.map(|time| (now, time)),
            timing: Timing::default(),
        }
    }

    fn press(&mut self, drag: Drag, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag = Some(drag);
        self.cursor = at;
        if drag == Drag::Fat {
            self.slide(at);
        }
        cx.notify();
    }

    fn moved(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else {
            return;
        };
        let by = to - self.cursor;
        self.cursor = to;
        let [dx, dy] = [by.x / self.area.size.height, by.y / self.area.size.height];
        match drag {
            Drag::Orbit => self.orbit(dx, dy),
            Drag::Pan => self.camera.pan(dx, -dy),
            Drag::Fat => self.slide(to),
        }
        cx.notify();
    }

    /// Turns the view, by parts of the height of the window.
    fn orbit(&mut self, dx: f32, dy: f32) {
        let OrbitCamera {
            yaw, pitch, target, ..
        } = self.camera;
        self.camera = self.camera.turned(yaw - 4.0 * dx, pitch + 4.0 * dy, target);
    }

    fn slide(&mut self, to: Point<Pixels>) {
        let along = (to.x - self.slider.left()) / self.slider.size.width;
        self.studio.set_fat(2.0 * along.clamp(0.0, 1.0) - 1.0);
        self.live.load(&self.studio);
    }

    /// Draws the creature into the space that GPUI has just laid out for it.
    fn draw(&mut self, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.area = area;
        let start = Instant::now();
        let frame = self.frame(window);
        let share = self.sharpness();
        let drawn = match &mut self.live {
            #[cfg(target_os = "macos")]
            Picture::Native(live) => live
                .draw(frame, share, window.scale_factor())
                .map(|drew| (drew, None)),
            Picture::Copied(copied) => copied.draw(frame, share, area, window).map(|drawn| {
                if drawn.again {
                    cx.on_next_frame(window, |_, _, cx| cx.notify());
                }
                (drawn.arrived.is_some(), drawn.arrived)
            }),
        };
        match drawn {
            Ok((true, late)) => self.timing.add(start, late),
            Ok((false, _)) => {}
            Err(error) => {
                eprintln!("flesh-gpui-trial: {error}");
                cx.quit();
            }
        }
    }

    fn step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(last) = &mut self.spinning {
            let seconds = last.elapsed().as_secs_f32();
            *last = Instant::now();
            self.orbit(SPIN * seconds, 0.0);
            window.request_animation_frame();
        }
        if self
            .until
            .is_some_and(|(start, time)| start.elapsed() > time)
        {
            self.until = None;
            let frame = self.frame(window);
            println!("{:?} pixels\n{}", frame.size, self.timing.report());
            #[cfg(target_os = "macos")]
            if let Picture::Native(live) = &self.live {
                println!("drawing alone:  {:.1} ms", live.cost(frame));
            }
            cx.quit();
        }
    }

    /// Part of the display's resolution to draw at. The system stretches the picture.
    fn sharpness(&self) -> f32 {
        let is_moving = self.drag.is_some() || self.spinning.is_some();
        if is_moving {
            self.moving_sharpness.unwrap_or(self.live.share())
        } else {
            1.0
        }
    }

    fn frame(&self, window: &Window) -> Frame {
        let scale = window.scale_factor() * self.sharpness();
        let pixels = |side: Pixels| (f32::from(side) * scale).round() as u32;
        Frame {
            camera: self.camera,
            size: [pixels(self.area.size.width), pixels(self.area.size.height)],
            samples: 1,
            show_bones: self.show_bones,
            bone_strength: 1.0,
            lit_bone: None,
            hot_handle: None,
            tool: Tool::Scar,
            ground: Some(self.ground),
        }
    }

    fn button(id: &'static str, text: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .px_3()
            .py_1p5()
            .rounded_lg()
            .cursor_pointer()
            .bg(if on {
                rgba(0xb8433cff)
            } else {
                rgba(0xffffff14)
            })
            .hover(|style| {
                style.bg(if on {
                    rgba(0xcc5148ff)
                } else {
                    rgba(0xffffff2a)
                })
            })
            .child(text)
    }

    fn fat_slider(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> impl IntoElement {
        let along = 0.5 + 0.5 * self.studio.fat();
        let view = view.clone();
        div()
            .id("fat")
            .relative()
            .w(px(220.0))
            .h(px(20.0))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press(Drag::Fat, event.position, cx);
                }),
            )
            .child(
                canvas(
                    move |bounds, _, cx| view.update(cx, |this, _| this.slider = bounds),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .w_full()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(rgba(0xffffff26)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .w(gpui::relative(along))
                    .h(px(4.0))
                    .rounded_full()
                    .bg(rgb(0xb8433c)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .left(gpui::relative(along))
                    .ml(px(-8.0))
                    .size(px(16.0))
                    .rounded_full()
                    .shadow_md()
                    .bg(rgb(0xf3e9dc)),
            )
    }

    /// Every tool, in as much height as there is. What does not fit scrolls.
    fn tool_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = Tool::ALL.map(|tool| {
            Self::button(tool.card().label, tool.card().label, tool == self.tool).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.tool = tool;
                    cx.notify();
                }),
            )
        });
        div()
            .id("tools")
            .occlude()
            .max_h_full()
            .overflow_y_scroll()
            .track_scroll(&self.tools)
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_xl()
            .bg(rgba(0x1b1614c0))
            .text_sm()
            .text_color(rgb(0xf3e9dc))
            .children(tools)
    }

    fn panel(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .max_w_full()
            .flex_wrap()
            // Keeps presses from going through to the creature.
            .occlude()
            .flex()
            .items_center()
            .gap_4()
            .p_3()
            .rounded_xl()
            .shadow_xl()
            .border_1()
            .border_color(rgba(0xffffff1f))
            // See-through, to find out whether GPUI blends with the live picture.
            .bg(rgba(0x1b1614c0))
            .text_sm()
            .text_color(rgb(0xf3e9dc))
            .child(
                Self::button("bones", "Bones", self.show_bones).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.show_bones = !this.show_bones;
                        cx.notify();
                    },
                )),
            )
            .child(
                Self::button("spin", "Spin", self.spinning.is_some()).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.spinning = match this.spinning {
                            Some(_) => None,
                            None => Some(Instant::now()),
                        };
                        cx.notify();
                    },
                )),
            )
            .child("Bony")
            .child(self.fat_slider(view, cx))
            .child("Plump")
            .child(
                div()
                    .w(px(56.0))
                    .text_color(rgba(0xf3e9dc99))
                    .child(format!("{:.0} fps", self.timing.rate())),
            )
            .child(div().w(px(92.0)).text_color(rgba(0xf3e9dc99)).child(
                match self.pen.as_ref().and_then(Pen::touch) {
                    Some(touch) if touch.is_eraser => {
                        format!("Eraser {:.0}%", 100.0 * touch.pressure)
                    }
                    Some(touch) => format!("Pen {:.0}%", 100.0 * touch.pressure),
                    None => "No pen".to_owned(),
                },
            ))
    }
}

impl Render for Trial {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.step(window, cx);
        let view = cx.entity();
        let draws = view.clone();
        let creature = canvas(
            |_, _, _| {},
            move |area, _, window, cx| {
                draws.update(cx, |this, cx| this.draw(area, window, cx));
                // A drag goes on over the panel and outside the window.
                let moves = draws.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        moves.update(cx, |this, cx| this.moved(event.position, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        draws.update(cx, |this, cx| {
                            // It is still again, so it can be sharp again.
                            if this.drag.take().is_some() {
                                cx.notify();
                            }
                        });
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press(Drag::Orbit, event.position, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press(Drag::Pan, event.position, cx);
                }),
            )
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, _, cx| {
                this.camera.zoom(match event.delta {
                    ScrollDelta::Lines(by) => by.y * 0.12,
                    ScrollDelta::Pixels(by) => f32::from(by.y) * 0.003,
                });
                cx.notify();
            }))
            .on_pinch(cx.listener(|this, event: &gpui::PinchEvent, _, cx| {
                this.camera.zoom(event.delta);
                cx.notify();
            }));
        div()
            .relative()
            .size_full()
            .children(self.live.element())
            .child(creature.absolute().size_full())
            .child(hand)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .p(px(20.0))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .items_start()
                            .child(self.tool_bar(cx)),
                    )
                    .child(self.panel(&view, cx)),
            )
    }
}
