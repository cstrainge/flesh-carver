//! How far one notch of the mouse wheel goes.

use std::time::{Duration, Instant};

/// How much closer one notch brings the creature: about a ninth of the way to it. It also sizes
/// the brush.
pub const NOTCH: f32 = 0.12;
/// Spun fast, a notch goes up to this many times as far.
const FASTEST: f32 = 3.0;
/// How many notches in a second are still slow, and how many are as fast as it gets.
const SPINS: [f32; 2] = [10.0, 30.0];

/// Turns what the system says into steps that are the same on every machine.
#[derive(Default)]
pub struct Wheel {
    /// When it turned last, and which way.
    last: Option<(Instant, bool)>,
}

impl Wheel {
    /// `lines` is how far the system would scroll a text, sideways and up.
    pub fn turn(&mut self, lines: [f32; 2], now: Instant) -> [f32; 2] {
        if cfg!(target_os = "macos") {
            // It makes fast turns longer by itself.
            return lines.map(|lines| lines * NOTCH);
        }
        let notches = [
            lines[0] / lines_per_notch(true),
            lines[1] / lines_per_notch(false),
        ];
        self.step(notches, now)
    }

    fn step(&mut self, notches: [f32; 2], now: Instant) -> [f32; 2] {
        let way = notches[0] + notches[1] > 0.0;
        let far = notches[0].abs().max(notches[1].abs());
        let last = self.last.replace((now, way));
        let gap = last.filter(|(_, was)| *was == way);
        let gap = gap.map(|(at, _)| now.saturating_duration_since(at));
        let speed = gap.map_or(0.0, |gap| {
            far / gap.max(Duration::from_millis(1)).as_secs_f32()
        });
        let [slow, fast] = SPINS;
        let spin = ((speed - slow) / (fast - slow)).clamp(0.0, 1.0);
        notches.map(|notches| notches * NOTCH * (1.0 + spin * (FASTEST - 1.0)))
    }
}

/// How many lines the system says for one notch. Windows lets people set it.
#[cfg(target_os = "windows")]
fn lines_per_notch(is_sideways: bool) -> f32 {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        SystemParametersInfoW,
    };
    // While Shift is down, GPUI counts letters and says that the wheel went sideways.
    let what = if is_sideways {
        SPI_GETWHEELSCROLLCHARS
    } else {
        SPI_GETWHEELSCROLLLINES
    };
    let mut lines = 3_u32;
    // SAFETY: Both of these write one `u32`.
    let got = unsafe {
        SystemParametersInfoW(
            what,
            0,
            Some((&raw mut lines).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    // It can be a whole page, which is a huge number, and GPUI multiplies with that too.
    if got.is_ok() && lines > 0 {
        lines as f32
    } else {
        3.0
    }
}

/// GPUI says three on Linux.
#[cfg(not(target_os = "windows"))]
fn lines_per_notch(_: bool) -> f32 {
    3.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_notches_are_small_and_fast_ones_get_there() {
        let mut wheel = Wheel::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(wheel.step([0.0, 1.0], at(0))[1], NOTCH);
        assert_eq!(wheel.step([0.0, 1.0], at(250))[1], NOTCH);
        assert_eq!(wheel.step([0.0, 1.0], at(500))[1], NOTCH);
        let fast = wheel.step([0.0, 1.0], at(520))[1];
        assert!((fast - FASTEST * NOTCH).abs() < 1e-6);
        // Turned back, it is slow again.
        assert_eq!(wheel.step([0.0, -1.0], at(540))[1], -NOTCH);
    }
}
