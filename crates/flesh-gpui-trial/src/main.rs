//! An experiment: can GPUI carry FleshCarver's interface?
//!
//! It shows the live creature with a few GPUI controls over it. Nothing is ever saved.

#[cfg(target_os = "macos")]
mod check;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod copied;
#[cfg(target_os = "macos")]
mod live;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod pen;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod timing;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod window;

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn main() -> std::process::ExitCode {
    window::main()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn main() {
    eprintln!("This trial is only for Windows and macOS.");
}
