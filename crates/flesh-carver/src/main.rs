use std::process::ExitCode;

use flesh_viewport::launch;

mod about;
mod ball;
mod expressions;
mod icon;
mod limits;
#[cfg(target_os = "macos")]
mod mac;
mod masks;
mod naming;
mod paint;
mod palette;
mod pen;
mod screen;
mod side;
mod timeline;
mod ui;
mod window;

fn main() -> ExitCode {
    if let Some(ended) = flesh_cli::run(std::env::args().skip(1)) {
        return ended;
    }
    launch::run(std::env::args().skip(1), flesh_cli::USAGE, window::run)
}
