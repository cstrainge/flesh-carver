//! `info` and `check`: what is in a creature, and whether all of it can be read.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use flesh_kernel::{Pose, Quat};
use serde_json::{Value, json};

use crate::{
    Failure, Problem,
    args::creatures,
    creature::{Changes, open},
    each,
};

pub const USAGE: &str = "\
Usage: flesh-carver info CREATURE... [--json]

Lists what a script can use: sliders with their values and limits, joints, masks and
layers. A folder stands for all .flesh files in it.

  --json  A list with an object for each creature, for other programs";

pub const CHECK_USAGE: &str = "\
Usage: flesh-carver check CREATURE...

Fails if anything in a creature cannot be read or used, and tells what and where. Also
lists the joints that its pose turns further than their limits let them. A folder stands
for all .flesh files in it.";

pub fn run(args: Vec<String>) -> Result<(), Problem> {
    let (wants_json, args): (Vec<_>, _) = args.into_iter().partition(|arg| arg == "--json");
    let paths = paths(args)?;
    let mut all = Vec::new();
    let done = each(
        &paths,
        |path| path,
        |path| {
            let info = info(path)?;
            if wants_json.is_empty() {
                print(&info);
            } else {
                all.push(info);
            }
            Ok(())
        },
    );
    if !wants_json.is_empty() {
        println!("{:#}", Value::Array(all));
    }
    done
}

pub fn check(args: Vec<String>) -> Result<(), Problem> {
    each(
        &paths(args)?,
        |path| path,
        |path| {
            let document = open(path, &Changes::default(), true)?;
            println!("{}: fine", path.display());
            if let Some(armature) = document.build().armature {
                let pose = document.carving().stance().pose(&armature);
                for (joint, turns) in armature.cut_short(&pose) {
                    let [asked, got] =
                        turns.map(|turn| turn.angle_between(Quat::IDENTITY).to_degrees());
                    let short = turns[0].angle_between(turns[1]).to_degrees();
                    println!(
                        "  {} is stopped by its limits: turned {asked:.0} degrees, it gets to \
                         {got:.0}, {short:.0} away",
                        armature.name(joint)
                    );
                }
            }
            Ok(())
        },
    )
}

fn paths(args: Vec<String>) -> Result<Vec<PathBuf>, String> {
    if let Some(flag) = args.iter().find(|arg| arg.starts_with('-')) {
        return Err(format!("unknown option {flag:?}"));
    }
    creatures(args.into_iter().map(PathBuf::from).collect())
}

fn info(path: &Path) -> Result<Value, Failure> {
    let document = open(path, &Changes::default(), false)?;
    let armature = document.build().armature.ok_or("it has no body yet")?;
    let joints = armature.joints(&Pose::default()).into_iter();
    let joints: Vec<_> = joints
        .map(|(joint, _)| armature.name(joint).to_owned())
        .collect();
    let plates = armature.plates().iter().map(|plate| plate.name.to_string());
    let named = joints.iter().cloned().chain(plates);
    let layers: BTreeSet<String> = named
        .filter_map(|name| Some(armature.export_layer(&name)?.to_owned()))
        .collect();
    let sliders = document.slider_settings().into_iter().map(|slider| {
        json!({
            "name": slider.name,
            "label": slider.label,
            "group": slider.group,
            "value": slider.value,
            "range": slider.range,
        })
    });
    let masks = document.carving().masks.iter();
    let masks = masks.map(|mask| json!({ "name": &*mask.name, "exports": mask.exports }));
    Ok(json!({
        "file": path.display().to_string(),
        "name": document.name(),
        "sliders": sliders.collect::<Vec<_>>(),
        "joints": joints,
        "masks": masks.collect::<Vec<_>>(),
        "layers": layers,
    }))
}

fn print(info: &Value) {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    println!("{}: {}", text(&info["file"]), text(&info["name"]));
    let list = |key: &str| info[key].as_array().into_iter().flatten();
    for slider in list("sliders") {
        println!(
            "  slider {} = {}, from {} to {} ({})",
            text(&slider["name"]),
            slider["value"],
            slider["range"][0],
            slider["range"][1],
            text(&slider["label"]),
        );
    }
    for mask in list("masks") {
        let kept = if mask["exports"] == true {
            ""
        } else {
            ", not exported"
        };
        println!("  mask {}{kept}", text(&mask["name"]));
    }
    for key in ["layers", "joints"] {
        let names: Vec<_> = list(key).map(text).collect();
        if !names.is_empty() {
            println!("  {key}: {}", names.join(", "));
        }
    }
}
