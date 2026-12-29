//! Remembers where the window is and what is open in it, and opens it the same way.

use std::time::Duration;

use flesh_viewport::place::{Panels, Place, Rect, Screen, Shape};
use gpui::{Bounds, DisplayId, Pixels, PlatformDisplay, Task, WindowBounds, point, px, size};

use super::*;

/// How long the window has to be still. While a system maximizes a window, it can have the new
/// size already and not say yet that it is maximized.
const STILL: Duration = Duration::from_millis(400);
/// A system can count the title bar as a part of the window when it tells the size, but not
/// when it opens one. More than this is no title bar, and somebody moved the window.
const FRAME: f32 = 64.0;

/// What was asked for when the window opened, and what is known since.
pub struct Placing {
    asked: Rect,
    /// What the system adds to the place and size that it was asked for. Without taking it off
    /// again, the window would creep a little with each start.
    adds: Option<Rect>,
    place: Place,
    /// The shape it should have, until it was looked at once.
    wants: Option<Shape>,
    wait: Option<Task<()>>,
}

impl Default for Placing {
    fn default() -> Self {
        let asked = Rect {
            at: [0.0; 2],
            size: [1280.0, 800.0],
        };
        let place = Place {
            shape: Shape::Normal,
            normal: asked,
            screen: None,
        };
        Self {
            asked,
            adds: None,
            place,
            wants: None,
            wait: None,
        }
    }
}

fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        at: [bounds.origin.x, bounds.origin.y].map(f32::from),
        size: [bounds.size.width, bounds.size.height].map(f32::from),
    }
}

fn less(one: Rect, other: Rect) -> Rect {
    Rect {
        at: [0, 1].map(|i| one.at[i] - other.at[i]),
        size: [0, 1].map(|i| one.size[i] - other.size[i]),
    }
}

fn name(screen: &dyn PlatformDisplay) -> Option<String> {
    Some(screen.uuid().ok()?.to_string())
}

/// Where the window opens: as it was, or else as big as is good for a first look.
pub fn opening(app: &App, cx: &gpui::App) -> (WindowBounds, Option<DisplayId>, Placing) {
    let mut displays = cx.displays();
    if let Some(first) = cx.primary_display() {
        displays.sort_by_key(|display| display.id() != first.id());
    }
    let screens = displays.iter().map(|display| {
        let free = rect(display.visible_bounds());
        let corner = rect(display.bounds()).at;
        let at = [0, 1].map(|i| free.at[i] - corner[i]);
        Screen {
            name: name(&**display),
            free: Rect { at, ..free },
        }
    });
    let screens: Vec<_> = screens.collect();
    let was = app.last_place();
    let fits = was.as_ref().and_then(|was| was.fit(&screens));
    let (index, asked, shape) = match (was, fits) {
        (Some(was), Some((index, asked))) => (index, asked, was.shape),
        _ => {
            let free = displays.first().map(|display| display.visible_bounds());
            let (shape, bounds) = match first_bounds(free, cx) {
                WindowBounds::Maximized(bounds) => (Shape::Maximized, bounds),
                other => (Shape::Normal, other.get_bounds()),
            };
            let corner = displays
                .first()
                .map_or([0.0; 2], |one| rect(one.bounds()).at);
            let all = rect(bounds);
            let at = [0, 1].map(|i| all.at[i] - corner[i]);
            (0, Rect { at, ..all }, shape)
        }
    };
    let display = displays.get(index);
    let corner = display.map_or(point(px(0.0), px(0.0)), |display| display.bounds().origin);
    let bounds = Bounds::new(
        corner + point(px(asked.at[0]), px(asked.at[1])),
        size(px(asked.size[0]), px(asked.size[1])),
    );
    let bounds = match shape {
        Shape::Normal => WindowBounds::Windowed(bounds),
        Shape::Maximized => WindowBounds::Maximized(bounds),
        Shape::Full => WindowBounds::Fullscreen(bounds),
    };
    let place = Place {
        shape,
        normal: asked,
        screen: display.and_then(|display| name(&**display)),
    };
    let placing = Placing {
        asked,
        adds: None,
        place,
        wants: Some(shape),
        wait: None,
    };
    (bounds, display.map(|display| display.id()), placing)
}

impl Placing {
    /// X11 tells a wrong place along with a new size, but a right one after a move. So with a
    /// new size, the window counts as being where it was.
    fn trust(&self, now: Rect) -> Rect {
        let was = &self.place;
        let adds = self.adds.unwrap_or(less(now, now));
        let grew = less(less(now, adds), was.normal).size;
        if was.shape == Shape::Normal && grew.iter().all(|n| n.abs() < 1.0) {
            return now;
        }
        Rect {
            at: [0, 1].map(|i| was.normal.at[i] + adds.at[i]),
            ..now
        }
    }

    /// What the window is like now, once it is still.
    fn see(&mut self, shape: Shape, now: Rect, screen: Option<String>) {
        self.place.shape = shape;
        self.place.screen = screen.or(self.place.screen.take());
        if shape != Shape::Normal {
            // Some systems call this size the normal one. It is not.
            return;
        }
        let adds = *self.adds.get_or_insert_with(|| {
            let more = less(now, self.asked);
            let is_frame = |n: &f32| n.abs() <= FRAME;
            if more.at.iter().chain(&more.size).all(is_frame) {
                more
            } else {
                less(now, now)
            }
        });
        self.place.normal = less(now, adds);
    }
}

impl Shell {
    /// Looks at the window whenever it was moved or changed its size.
    pub(super) fn watch_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_bounds(window, Self::wait_for_place)
            .detach();
        self.wait_for_place(window, cx);
    }

    fn wait_for_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let still = cx.background_executor().timer(STILL);
        self.placing.wait = Some(cx.spawn_in(window, async move |this, cx| {
            still.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.placing.wait = None;
                // X11 forgets this if it is asked before the window is on the screen.
                let wants = this.placing.wants.take();
                let is_large = window.is_maximized() || window.is_fullscreen();
                if cfg!(target_os = "linux") && !is_large {
                    match wants {
                        Some(Shape::Maximized) => window.zoom_window(),
                        Some(Shape::Full) => window.toggle_fullscreen(),
                        _ => {}
                    }
                    if wants.is_some_and(|wants| wants != Shape::Normal) {
                        this.wait_for_place(window, cx);
                        return;
                    }
                }
                this.keep_place(window, cx);
            });
        }));
    }

    /// Writes down where the window is, if that is not in the file yet.
    pub(super) fn keep_place(&mut self, window: &Window, cx: &gpui::App) {
        // In the Dock or the task bar it is whatever it was before.
        if !window.is_visible() {
            return;
        }
        let shape = if window.is_fullscreen() {
            Shape::Full
        } else if window.is_maximized() {
            Shape::Maximized
        } else {
            Shape::Normal
        };
        let mut now = rect(window.window_bounds().get_bounds());
        let screen = window.display(cx);
        if let Some(screen) = &screen {
            let corner = rect(screen.bounds()).at;
            now.at = [0, 1].map(|i| now.at[i] - corner[i]);
        }
        if cfg!(target_os = "linux") {
            now = self.placing.trust(now);
        }
        self.placing
            .see(shape, now, screen.and_then(|screen| name(&*screen)));
        self.app.keep_place(&self.placing.place);
    }

    /// Opens and folds what was open and folded the last time.
    pub(super) fn put_panels(&mut self) {
        let panels = self.app.panels();
        self.folds.side = panels.hides_settings;
        self.side.fold(panels.folded);
        self.bar.pin_all(panels.pins);
        if panels.help != self.app.desk().has_help_open {
            let action = Action::OpenHelp(panels.help);
            self.app.answer(vec![action], None, false);
        }
    }

    pub(super) fn keep_panels(&mut self) {
        if self.app.take_panels() {
            return self.put_panels();
        }
        let desk = self.app.desk();
        let panels = Panels {
            hides_settings: self.folds.side,
            help: desk.has_help_open,
            folded: self.side.folded(),
            pins: self.bar.own_pins(),
        };
        self.app.keep_panels(panels);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASKED: Rect = Rect {
        at: [100.0, 50.0],
        size: [1200.0, 700.0],
    };

    fn placing(shape: Shape) -> Placing {
        let place = Place {
            shape,
            normal: ASKED,
            screen: None,
        };
        Placing {
            asked: ASKED,
            adds: None,
            place,
            wants: None,
            wait: None,
        }
    }

    #[test]
    fn the_size_from_before_maximizing_is_kept() {
        let mut placing = placing(Shape::Normal);
        placing.see(Shape::Normal, ASKED, None);
        let moved = Rect {
            at: [300.0, 90.0],
            size: [900.0, 600.0],
        };
        placing.see(Shape::Normal, moved, None);
        let all = Rect {
            at: [0.0, 0.0],
            size: [2560.0, 1400.0],
        };
        for shape in [Shape::Maximized, Shape::Full] {
            placing.see(shape, all, None);
            assert_eq!(placing.place.normal, moved);
            assert_eq!(placing.place.shape, shape);
        }
    }

    #[test]
    fn a_wrong_place_with_a_new_size_is_not_believed() {
        let mut placing = placing(Shape::Normal);
        placing.see(Shape::Normal, ASKED, None);
        let wrong = Rect {
            at: [1.0, 20.0],
            size: [900.0, 600.0],
        };
        placing.see(Shape::Normal, placing.trust(wrong), None);
        assert_eq!(
            placing.place.normal,
            Rect {
                at: ASKED.at,
                ..wrong
            }
        );
        let moved = Rect {
            at: [7.0, 80.0],
            ..wrong
        };
        placing.see(Shape::Normal, placing.trust(moved), None);
        assert_eq!(placing.place.normal, moved);
    }

    #[test]
    fn a_title_bar_does_not_make_it_creep() {
        // A Mac counts the title bar in, and a window manager puts it above.
        for more in [[0.0, 0.0, 0.0, 28.0], [1.0, 22.0, 0.0, 0.0]] {
            for shape in [Shape::Normal, Shape::Maximized] {
                let mut placing = placing(shape);
                let told = |of: Rect| Rect {
                    at: [of.at[0] + more[0], of.at[1] + more[1]],
                    size: [of.size[0] + more[2], of.size[1] + more[3]],
                };
                placing.see(shape, told(ASKED), None);
                placing.see(Shape::Normal, told(ASKED), None);
                assert_eq!(placing.place.normal, ASKED);
                let larger = Rect {
                    at: [10.0, 40.0],
                    size: [1300.0, 720.0],
                };
                placing.see(Shape::Normal, told(larger), None);
                assert_eq!(placing.place.normal, larger);
            }
        }
    }
}
