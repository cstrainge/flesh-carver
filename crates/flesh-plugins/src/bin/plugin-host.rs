//! A plugin's process without the rest of the program, for the tests.
use std::{path::Path, process::ExitCode};

fn main() -> ExitCode {
    let main = std::env::args().nth(2).expect("a plugin");
    flesh_plugins::serve(Path::new(&main))
}
