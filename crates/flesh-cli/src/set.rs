//! `set`: changes a creature and saves it.

use std::{
    f32::consts::PI,
    fs,
    path::{Path, PathBuf},
};

use flesh_kernel::{Quat, Vec3};

use crate::{
    Failure, Problem,
    args::{fat, is_creature, length, pair, slider, value},
    creature::{Changes, studio},
    each,
};

pub const USAGE: &str = "\
Usage: flesh-carver set CREATURE.flesh [NAME=VALUE...] [options] --out FILE.flesh

Moves a creature's sliders and joints and saves the result as another creature.

  NAME=VALUE         Move a slider. `flesh-carver info` lists them
  --fat AMOUNT       From -1, skin and bones, to 1, plump
  --height LENGTH    How tall the real creature is, such as 80m, 12mm or 6ft. Everything
                     on it grows or shrinks along
  --relax            Turn all joints back to rest first
  --turn JOINT=X,Y,Z Turn a joint from rest, by degrees around an axis that is as long as
                     the angle: 0,0,90 is a quarter turn around z. Can be repeated
  --out FILE.flesh   Where to save it
  --force            Replace that file if there is one
  --in-place         Save it in its own file instead
  --strict           Fail if anything in the creature cannot be read, instead of leaving it out";

#[derive(Default)]
struct Pose {
    height: Option<f64>,
    relaxes: bool,
    turns: Vec<(String, Quat)>,
}

/// Where the result goes.
enum Place {
    Itself,
    Other { path: PathBuf, replaces: bool },
}

pub fn run(args: Vec<String>) -> Result<(), Problem> {
    let mut args = args.into_iter();
    let mut from: Option<PathBuf> = None;
    let mut changes = Changes::default();
    let mut pose = Pose::default();
    let (mut out, mut replaces, mut in_place, mut strict) = (None, false, false, false);
    while let Some(flag) = args.next() {
        let mut value = || value(&flag, &mut args);
        match &*flag {
            "--fat" => changes.fat = Some(fat(&value()?)?),
            "--height" => pose.height = Some(length(&flag, &value()?)?),
            "--relax" => pose.relaxes = true,
            "--turn" => pose.turns.push(turn(&value()?)?),
            "--out" => out = Some(PathBuf::from(value()?)),
            "--force" => replaces = true,
            "--in-place" => in_place = true,
            "--strict" => strict = true,
            _ if flag.starts_with('-') => return Err(format!("unknown option {flag:?}").into()),
            _ if from.is_none() => from = Some(flag.into()),
            _ => changes.sliders.push(slider("a slider", &flag)?),
        }
    }
    let from = from.ok_or("which creature? Name a .flesh file".to_owned())?;
    let place = match (out, in_place) {
        (Some(_), true) => return Err("pick --out or --in-place".to_owned().into()),
        (None, false) => {
            let problem = "where to? Name a new file with --out, or use --in-place";
            return Err(problem.to_owned().into());
        }
        (None, true) => Place::Itself,
        (Some(path), false) if !is_creature(&path) => {
            return Err(format!("{} does not end in .flesh", path.display()).into());
        }
        (Some(path), false) => Place::Other { path, replaces },
    };
    each(
        [from],
        |from| from,
        |from| one(from, &changes, &pose, &place, strict),
    )
}

fn turn(text: &str) -> Result<(String, Quat), String> {
    let (joint, by) = pair("--turn", text)?;
    let by: Option<Vec<f32>> = by.split(',').map(|n| n.trim().parse().ok()).collect();
    match by.as_deref() {
        Some(&[x, y, z]) if [x, y, z].iter().all(|n| n.is_finite()) => {
            let by = Vec3::new(x, y, z) * (PI / 180.0);
            Ok((joint.to_owned(), Quat::from_scaled_axis(by)))
        }
        _ => Err(format!("--turn needs JOINT=X,Y,Z in degrees, not {text:?}")),
    }
}

fn one(
    from: &Path,
    changes: &Changes,
    pose: &Pose,
    place: &Place,
    strict: bool,
) -> Result<(), Failure> {
    if let Place::Other { path, replaces } = place {
        let real = |path: &Path| fs::canonicalize(path).ok();
        if real(path).is_some_and(|to| Some(to) == real(from)) {
            return Err("--out is the creature itself. Use --in-place to change that".into());
        }
        if !replaces && path.exists() {
            return Err(format!("{} exists. Use --force to replace it", path.display()).into());
        }
    }
    let mut studio = studio(from, changes, strict)?;
    if let Some(height) = pose.height
        && !studio.set_height(height)
    {
        return Err("something in it keeps its size from changing".into());
    }
    if pose.relaxes {
        studio.relax();
    }
    for (joint, by) in &pose.turns {
        let turned = studio.turn_joint(joint, *by);
        let turned = turned
            .ok_or_else(|| format!("it has no joint {joint:?}. `flesh-carver info` lists them"))?;
        let short = turned.angle_between(*by).to_degrees();
        if short > 0.5 {
            eprintln!(
                "{}: {joint} stops {short:.0} degrees short, at its limits",
                from.display()
            );
        }
    }
    let to = match place {
        Place::Itself => {
            studio.save()?;
            from
        }
        Place::Other { path, .. } => {
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)
                    .map_err(|error| format!("cannot make {}: {error}", folder.display()))?;
            }
            studio.save_as(path)?;
            path
        }
    };
    println!("{}: saved as {}", from.display(), to.display());
    Ok(())
}
