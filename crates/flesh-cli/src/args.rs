//! Reading what was typed.

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use flesh_creature::Unit;

/// The value after a flag.
pub fn value(flag: &str, args: &mut impl Iterator<Item = String>) -> Result<String, String> {
    args.next().ok_or(format!("{flag} needs a value"))
}

pub fn number<T: FromStr>(flag: &str, text: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{flag} needs a number, not {text:?}"))
}

/// Splits `NAME=VALUE`.
pub fn pair<'a>(flag: &str, text: &'a str) -> Result<(&'a str, &'a str), String> {
    text.split_once('=')
        .filter(|(name, _)| !name.is_empty())
        .ok_or(format!("{flag} needs NAME=VALUE, not {text:?}"))
}

pub fn slider(flag: &str, text: &str) -> Result<(String, f64), String> {
    let (name, at) = pair(flag, text)?;
    match at.parse::<f64>() {
        Ok(at) if at.is_finite() => Ok((name.to_owned(), at)),
        _ => Err(format!("{flag} {name} needs a number, not {at:?}")),
    }
}

/// How many meters a unit is.
pub fn unit(name: &str) -> Result<f32, String> {
    let unit = Unit::from_name(name);
    let unit = unit.ok_or(format!("--unit is mm, cm, m, in or ft, not {name:?}"))?;
    Ok(unit.meters() as f32)
}

/// Reads a length with its unit, in meters.
pub fn length(flag: &str, text: &str) -> Result<f64, String> {
    // Without one, nobody could tell a kaiju from an ant.
    let has_unit = text.ends_with(|c: char| !c.is_ascii_digit() && c != '.');
    let length = Unit::Meters.parse(text).filter(|_| has_unit);
    length.ok_or(format!(
        "{flag} needs a length such as 80m, 12mm or 6ft, not {text:?}"
    ))
}

pub fn fat(text: &str) -> Result<f32, String> {
    let fat = number("--fat", text)?;
    if (-1.0..=1.0).contains(&fat) {
        Ok(fat)
    } else {
        Err("--fat goes from -1 to 1".into())
    }
}

/// The creatures that were named. A folder stands for all in it that end in `.flesh`, by
/// name, because not every shell fills in `*.flesh`.
pub fn creatures(named: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    for path in named {
        if !path.is_dir() {
            found.push(path);
            continue;
        }
        let failed = |error| format!("cannot read {}: {error}", path.display());
        let mut inside = Vec::new();
        for entry in fs::read_dir(&path).map_err(failed)? {
            let file = entry.map_err(failed)?.path();
            if is_creature(&file) && file.is_file() {
                inside.push(file);
            }
        }
        if inside.is_empty() {
            return Err(format!("{} has no .flesh files in it", path.display()));
        }
        inside.sort();
        found.append(&mut inside);
    }
    if found.is_empty() {
        return Err("which creature? Name a .flesh file".into());
    }
    Ok(found)
}

pub fn is_creature(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("flesh"))
}
