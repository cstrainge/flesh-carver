//! `flesh-carver` in a terminal. The program itself is made for windows, so that no black console
//! opens beside it, but then a terminal neither waits for it nor learns how it ended. This does
//! both. Windows takes a .com before an .exe of the same name, so nobody has to know.

use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let ended = std::env::current_exe().and_then(|own| {
        let program = own.with_extension("exe");
        Command::new(program)
            .args(std::env::args_os().skip(1))
            .status()
    });
    match ended {
        Ok(status) => ExitCode::from(
            status
                .code()
                .map_or(1, |code| u8::try_from(code).unwrap_or(1)),
        ),
        Err(error) => {
            eprintln!("flesh-carver: {error}");
            ExitCode::FAILURE
        }
    }
}
