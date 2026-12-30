//! `print`: a creature in, one solid for a resin printer out.

use std::path::PathBuf;

use flesh_viewport::{Print, export::print};

use crate::{
    Problem,
    args::{creatures, fat, number, slider, value},
    creature::{Changes, studio},
    each,
};

pub const USAGE: &str = "\
Usage: flesh-carver print CREATURE... [options]

Makes one closed solid of each creature, in the pose it was saved in, with everything that
shows: plates, eyes, teeth, sculpting and scars. A folder stands for all .flesh files in it.
The .stl files go next to their creatures.

  --out FILE.stl     Where to put it, for a single creature
  --size MM          How long its longest side gets (default 100)
  --hollow MM        Make it hollow with walls this thick, and holes to drain it
  --pieces MM        Cut it into pieces up to this long, which peg together. They go in a folder
  --gap MM           How much room pegs have on each side (default 0.2)
  --set NAME=VALUE   Move a slider first. Can be repeated. The creature's file stays as it is
  --fat AMOUNT       From -1, skin and bones, to 1, plump
  --strict           Fail if anything in a creature cannot be read, instead of leaving it out";

pub fn run(args: Vec<String>) -> Result<(), Problem> {
    let mut args = args.into_iter();
    let mut named = Vec::new();
    let mut changes = Changes::default();
    let mut how = Print::default();
    let (mut out, mut strict) = (None, false);
    while let Some(flag) = args.next() {
        let mut value = || value(&flag, &mut args);
        match &*flag {
            "--out" => out = Some(PathBuf::from(value()?)),
            "--size" => how.size = length(&flag, &value()?, [5.0, 2000.0])?,
            "--hollow" => how.wall = Some(length(&flag, &value()?, [0.5, 50.0])?),
            "--pieces" => how.most = Some(length(&flag, &value()?, [20.0, 2000.0])?),
            "--gap" => how.gap = length(&flag, &value()?, [0.0, 2.0])?,
            "--set" => changes.sliders.push(slider(&flag, &value()?)?),
            "--fat" => changes.fat = Some(fat(&value()?)?),
            "--strict" => strict = true,
            _ if flag.starts_with('-') => return Err(format!("unknown option {flag:?}").into()),
            _ => named.push(flag.into()),
        }
    }
    let from = creatures(named)?;
    if out.is_some() && from.len() > 1 {
        return Err("--out is for a single creature".to_owned().into());
    }
    each(
        &from,
        |from| from,
        |from| {
            let studio = studio(from, &changes, strict)?;
            let to = out.clone().unwrap_or_else(|| from.with_extension("stl"));
            let told = print(&studio.standing_flesh(), studio.strokes(), &how, &to)
                .map_err(|error| format!("cannot print to {}: {error}", to.display()))?;
            println!("{}: {told}", from.display());
            Ok(())
        },
    )
}

fn length(flag: &str, text: &str, [low, high]: [f32; 2]) -> Result<f32, String> {
    let length: f32 = number(flag, text)?;
    if (low..=high).contains(&length) {
        Ok(length)
    } else {
        Err(format!("{flag} goes from {low} to {high}"))
    }
}
