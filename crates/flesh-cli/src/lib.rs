//! Commands for scripts and build processes. None of them opens a window or needs a
//! graphics card, and none asks anything.
//!
//! The program calls [`run`] first and only opens its window if that returns `None`.
//!
//! What a build can count on:
//!
//! - It ends with 0 if all went well, 1 if something failed and 2 if the command itself makes
//!   no sense. One bad creature does not keep the others from being done.
//! - Results go to the standard output, and problems to the standard error, with the name of
//!   the file in front.
//! - The same creature and options give the same files, byte for byte, on the same
//!   computer.
//! - A creature's file is only written by `set`, and replaced only if that was asked for.

mod args;
mod creature;
mod export;
mod info;
mod print;
mod set;

use std::{error::Error, path::Path, process::ExitCode};

/// The part about commands in what `--help` prints.
pub const USAGE: &str = "\
Commands, which open no window and need no graphics card:

  export CREATURE...  Make .fbx or .obj files for a game engine
  print CREATURE      Make an .stl file for a resin printer
  set CREATURE        Move sliders or joints and save the result
  info CREATURE...    List sliders, joints, masks and layers
  check CREATURE...   Fail if anything in a creature cannot be read

COMMAND --help tells more.";

type Failure = Box<dyn Error>;

type Command = fn(Vec<String>) -> Result<(), Problem>;

/// Why a command did not work.
enum Problem {
    /// It makes no sense, whatever the creatures are.
    Usage(String),
    /// This many creatures failed, which was told already.
    Failed,
}

impl From<String> for Problem {
    fn from(problem: String) -> Self {
        Problem::Usage(problem)
    }
}

/// Runs a command. `args` are those after the name of the program. Returns `None` if they
/// do not start with a command.
pub fn run(args: impl IntoIterator<Item = String>) -> Option<ExitCode> {
    let mut args = args.into_iter();
    let command = args.next()?;
    let args: Vec<String> = args.collect();
    let (run, usage): (Command, _) = match &*command {
        "export" => (export::run, export::USAGE),
        "print" => (print::run, print::USAGE),
        "set" => (set::run, set::USAGE),
        "info" => (info::run, info::USAGE),
        "check" => (info::check, info::CHECK_USAGE),
        _ => return None,
    };
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{usage}");
        return Some(ExitCode::SUCCESS);
    }
    Some(match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Problem::Failed) => ExitCode::FAILURE,
        Err(Problem::Usage(problem)) => {
            eprintln!("{problem}\n\n{usage}");
            ExitCode::from(2)
        }
    })
}

/// Does something with every creature, and goes on when one fails.
fn each<T>(
    items: impl IntoIterator<Item = T>,
    path: impl Fn(&T) -> &Path,
    mut work: impl FnMut(&T) -> Result<(), Failure>,
) -> Result<(), Problem> {
    let mut failed = false;
    for item in items {
        if let Err(error) = work(&item) {
            failed = true;
            let path = path(&item).display().to_string();
            for line in error.to_string().lines() {
                // Problems in the text of a file have its name and the line in front.
                let told = if line.starts_with(&path) {
                    line.to_owned()
                } else {
                    format!("{path}: {line}")
                };
                eprintln!("{told}");
            }
        }
    }
    if failed { Err(Problem::Failed) } else { Ok(()) }
}
