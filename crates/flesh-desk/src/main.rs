//! FleshCarver in a window made with GPUI. It is going to replace the one in `flesh-carver`,
//! which has all of the panels until then.
//!
//! Do not run it on a Mac for now. On 28 December 2026 the graphics card of a MacBook with an
//! A18 Pro restarted 7 times in two runs of it, which took other programs down too. The likely
//! cause, not proven, was one sharp image that took the card too long. Images are drawn in
//! strips since then, but nobody has tried that on a Mac yet.

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod bar;
#[cfg(all(feature = "check", target_os = "macos"))]
mod check;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod colors;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod copied;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod forms;
#[cfg(target_os = "macos")]
mod live;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod look;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod menus;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod outline;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod over;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod paint;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod path;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod pen;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod rooms;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod side;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod stack;
mod start;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod timeline;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod view;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod window;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> std::process::ExitCode {
    window::main()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn main() -> std::process::ExitCode {
    eprintln!("flesh-desk only runs on Windows, macOS and Linux. Use flesh-carver.");
    std::process::ExitCode::FAILURE
}
