//! Every place the mouse went during a drag. The system only reports the latest one when the
//! app is busy, and a stroke needs them all.

use flesh_viewport::hand::Point;
use gpui::Window;

#[derive(Default)]
pub struct Path {
    system: system::Path,
}

impl Path {
    /// Call it when a button goes down.
    pub fn start(&mut self) {
        self.system.start();
    }

    /// The places since the last call that the system has not reported, oldest first, in
    /// pixels of the window. Call it while the move that it did report is dealt with.
    pub fn missed(&mut self, window: &Window) -> Vec<Point> {
        self.system.missed(window)
    }

    /// Call it when the button goes up.
    pub fn stop(&mut self) {
        self.system.stop();
    }
}

/// A Mac reports every place if asked to, so none are missed. It costs power, so it only
/// does so during a drag.
#[cfg(target_os = "macos")]
mod system {
    use flesh_viewport::hand::Point;
    use gpui::Window;
    use objc2_app_kit::NSEvent;

    #[derive(Default)]
    pub struct Path;

    impl Path {
        pub fn start(&mut self) {
            NSEvent::setMouseCoalescingEnabled(false);
        }

        pub fn missed(&mut self, _: &Window) -> Vec<Point> {
            Vec::new()
        }

        pub fn stop(&mut self) {
            NSEvent::setMouseCoalescingEnabled(true);
        }
    }
}

/// Nobody has asked X11 or Wayland for them yet.
#[cfg(target_os = "linux")]
mod system {
    use flesh_viewport::hand::Point;
    use gpui::Window;

    #[derive(Default)]
    pub struct Path;

    impl Path {
        pub fn start(&mut self) {}

        pub fn missed(&mut self, _: &Window) -> Vec<Point> {
            Vec::new()
        }

        pub fn stop(&mut self) {}
    }
}

/// Windows remembers the last 64 places and can be asked for them.
#[cfg(target_os = "windows")]
mod system {
    use flesh_viewport::hand::Point;
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ScreenToClient,
        UI::{
            Input::KeyboardAndMouse::{
                GMMP_USE_DISPLAY_POINTS, GetMouseMovePointsEx, MOUSEMOVEPOINT,
            },
            WindowsAndMessaging::{GetMessagePos, GetMessageTime},
        },
    };

    /// The last place that was dealt with, on the screen, and when that was.
    #[derive(Default)]
    pub struct Path(Option<super::Spot>);

    impl Path {
        pub fn start(&mut self) {
            self.0 = Some(reported());
        }

        pub fn missed(&mut self, window: &Window) -> Vec<Point> {
            let Some(last) = self.0 else {
                return Vec::new();
            };
            let now = reported();
            self.0 = Some(now);
            let Some(window) = handle(window) else {
                return Vec::new();
            };
            let missed = super::between(&remembered(now), last, now);
            let in_window = missed.into_iter().filter_map(|spot| {
                let mut at = POINT {
                    x: spot.x,
                    y: spot.y,
                };
                // SAFETY: It writes to a local.
                let is_known = unsafe { ScreenToClient(window, &mut at) };
                is_known
                    .as_bool()
                    .then(|| Point::new(at.x.into(), at.y.into()))
            });
            in_window.collect()
        }

        pub fn stop(&mut self) {
            self.0 = None;
        }
    }

    fn handle(window: &Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        }
    }

    /// What the message says that is being dealt with.
    fn reported() -> super::Spot {
        // SAFETY: They only read what this thread was sent.
        let (at, time) = unsafe { (GetMessagePos(), GetMessageTime()) };
        super::Spot {
            x: super::signed(at & 0xFFFF),
            y: super::signed(at >> 16),
            time: time as u32,
        }
    }

    /// What Windows remembers up to this place, newest first.
    fn remembered(now: super::Spot) -> Vec<super::Spot> {
        let newest = MOUSEMOVEPOINT {
            // It wants places on screens left of or above the first one this way.
            x: now.x & 0xFFFF,
            y: now.y & 0xFFFF,
            time: now.time,
            dwExtraInfo: 0,
        };
        let mut spots = [MOUSEMOVEPOINT::default(); 64];
        // SAFETY: Both are of the size that it is told.
        let count = unsafe {
            GetMouseMovePointsEx(
                size_of::<MOUSEMOVEPOINT>() as u32,
                &newest,
                &mut spots,
                GMMP_USE_DISPLAY_POINTS,
            )
        };
        // It is -1 if Windows does not remember this place.
        let count = usize::try_from(count).unwrap_or(0).min(spots.len());
        let spots = spots[..count].iter().map(|spot| super::Spot {
            x: super::signed(spot.x as u32 & 0xFFFF),
            y: super::signed(spot.y as u32 & 0xFFFF),
            time: spot.time,
        });
        spots.collect()
    }
}

/// A place on the screen, and when the mouse was there, in milliseconds.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spot {
    x: i32,
    y: i32,
    time: u32,
}

/// Screens left of or above the first one have places below 0, which come as 16 bits.
#[cfg(any(target_os = "windows", test))]
fn signed(half: u32) -> i32 {
    i32::from(half as u16 as i16)
}

/// The places after `last` and before `now`, oldest first. They come newest first, starting
/// with `now`, and go back further than anyone asked.
#[cfg(any(target_os = "windows", test))]
fn between(remembered: &[Spot], last: Spot, now: Spot) -> Vec<Spot> {
    // The clock starts over after 49 days.
    let since = |spot: &Spot| spot.time.wrapping_sub(last.time) as i32;
    let mut missed: Vec<Spot> = remembered
        .iter()
        .skip_while(|spot| **spot == now)
        .take_while(|spot| since(spot) >= 0 && **spot != last)
        .copied()
        .collect();
    missed.reverse();
    missed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(x: i32, time: u32) -> Spot {
        Spot { x, y: 0, time }
    }

    #[test]
    fn only_the_places_since_the_last_one_are_missed() {
        let remembered = [
            spot(9, 108),
            spot(7, 105),
            spot(6, 104),
            spot(4, 100),
            spot(1, 90),
        ];
        let missed = between(&remembered, spot(4, 100), spot(9, 108));
        assert_eq!(missed, [spot(6, 104), spot(7, 105)]);
        assert!(between(&remembered[..1], spot(4, 100), spot(9, 108)).is_empty());
        assert!(between(&[], spot(4, 100), spot(9, 108)).is_empty());
    }

    #[test]
    fn old_places_stay_out_even_if_the_last_one_was_forgotten() {
        let remembered = [spot(9, 108), spot(7, 105), spot(1, 90)];
        let missed = between(&remembered, spot(4, 100), spot(9, 108));
        assert_eq!(missed, [spot(7, 105)]);
    }

    #[test]
    fn the_clock_can_start_over() {
        let last = spot(1, u32::MAX - 2);
        let remembered = [spot(3, 4), spot(2, 1), last];
        assert_eq!(between(&remembered, last, spot(3, 4)), [spot(2, 1)]);
    }

    #[test]
    fn screens_on_the_left_are_below_zero() {
        assert_eq!(signed(0xFFFF), -1);
        assert_eq!(signed(1920), 1920);
    }
}
