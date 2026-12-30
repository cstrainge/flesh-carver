//! Commands for scripts and build processes. None of them opens a window or needs a
//! graphics card, and none asks anything. Only `replay` draws with one, if there is one.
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
//! - What was exported to a folder is not made again as long as nothing about it changed.
//! - A creature's file is only written by `set`, and replaced only if that was asked for.

mod args;
mod creature;
mod export;
mod info;
mod ledger;
pub mod plugins;
mod print;
mod replay;
mod set;
mod variants;

use std::{error::Error, path::Path, process::ExitCode};

/// The part about commands in what `--help` prints.
pub const USAGE: &str = "\
Commands, which open no window and need no graphics card:

  export CREATURE...  Make .fbx, .glb or .obj files for a game engine
  print CREATURE      Make an .stl file for a resin printer
  set CREATURE        Move sliders or joints and save the result
  info CREATURE...    List sliders, joints, masks and layers
  check CREATURE...   Fail if anything in a creature cannot be read
  plugins             List the tools and commands in TypeScript, and whether they start
  run PLUGIN.COMMAND  Run a command of a plugin on a creature
  replay RECORDING    Do again what was recorded in the window, and tell what happened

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
        "replay" => (replay::run, replay::USAGE),
        "check" => (info::check, info::CHECK_USAGE),
        "plugins" => return Some(plugins::list()),
        "run" => return Some(plugins::run(args)),
        "time-plugins" => return Some(plugins::time(args)),
        flesh_plugins::HOST_FLAG => {
            return Some(flesh_plugins::serve(Path::new(args.first()?)));
        }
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
            complain(&path(&item).display().to_string(), &error.to_string());
        }
    }
    if failed { Err(Problem::Failed) } else { Ok(()) }
}

/// Tells what is wrong with something.
fn complain(about: &str, problem: &str) {
    for line in problem.lines() {
        // Problems in the text of a file have its name and the line in front.
        if line.starts_with(about) {
            eprintln!("{line}");
        } else {
            eprintln!("{about}: {line}");
        }
    }
}
