//! How far one notch of the mouse wheel goes.

/// How much closer one notch brings the creature: about a ninth of the way to it. It also sizes
/// the brush.
pub const NOTCH: f32 = 0.12;

/// Turns what the system says into steps that are the same on every machine. It must not look at
/// the time: while a picture takes long, notches wait and then arrive all at once, and they
/// would count as a fast spin. A wheel with fine steps sends parts of a notch.
///
/// `lines` is how far the system would scroll a text, sideways and up.
pub fn turned(lines: [f32; 2]) -> [f32; 2] {
    if cfg!(target_os = "macos") {
        // It makes fast turns longer by itself.
        return lines.map(|lines| lines * NOTCH);
    }
    [
        lines[0] / lines_per_notch(true) * NOTCH,
        lines[1] / lines_per_notch(false) * NOTCH,
    ]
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
