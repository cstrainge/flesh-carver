//! Flesh Carver in its window, which is made with GPUI.
//!
//! Not tried on a Mac since 28 December 2026, when the graphics card of a MacBook with an A18 Pro
//! restarted 7 times in two runs of it, which took other programs down too. The likely cause, not
//! proven, was one sharp image that took the card too long. Images are drawn in strips since
//! then. Once it has run well there, take this out, and the warnings in `window::run` and in the
//! README.

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod ahead;
mod bar;
#[cfg(all(feature = "check", target_os = "macos"))]
mod check;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod colors;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod copied;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod forms;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod help;
mod layers;
#[cfg(target_os = "macos")]
mod live;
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
mod wheel;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod window;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> std::process::ExitCode {
    window::main()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn main() -> std::process::ExitCode {
    eprintln!("Flesh Carver only runs on Windows, macOS and Linux.");
    std::process::ExitCode::FAILURE
}
