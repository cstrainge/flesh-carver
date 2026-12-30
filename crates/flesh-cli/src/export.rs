//! `export`: creatures in, files for a game engine out.

use std::{
    collections::HashMap,
    fs,
    num::NonZero,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    thread,
    time::Instant,
};

use flesh_creature::Document;
use flesh_kernel::Quat;
use flesh_viewport::{
    engines::{self, Project},
    export::{Settings, Skeleton, export},
};

use crate::{
    Failure, Problem,
    args::{creatures, fat, number, slider, unit, value},
    complain,
    creature::{Changes, open, ready},
    ledger, variants,
};

pub const USAGE: &str = "\
Usage: flesh-carver export CREATURE... [options]

Makes a mesh of each creature at rest. A folder stands for all .flesh files in it. Files
that were exported before are replaced, creatures never are.

  --out FILE         Where to put it, for a single creature. Ends in .fbx, .glb or
                     .obj
  --out-dir FOLDER   Where to put them, named after the creatures. The folder is made if
                     need be. Without either, they go next to their creatures
  --format KIND      With --out-dir or neither: fbx (default) has bones, textures and all
                     levels of detail, glb has the same with one level, for
                     Godot and other engines, obj has quads alone
  --set NAME=VALUE   Move a slider first. Can be repeated. The creature's file stays as it is
  --fat AMOUNT       From -1, skin and bones, to 1, plump
  --layers           Bones and flesh in a file each
  --unreal           An .fbx to drop into Unreal with nothing to set: one mesh on a root bone,
                     and names that start with the creature's
  --send-to PROJECT  The same, but straight into an Unreal, Godot or Unity project on this computer,
                     given as its folder, .uproject or project.godot. The first time adds a
                     plugin to it, which brings creatures into the open editor, with materials
                     and moves
  --lod N            For glb and obj: which level of detail, from 0, the finest (default), to 2
  --unit UNIT        mm, cm, m, in or ft, for a tool that expects something else than
                     centimeters in an .fbx, which says so itself, and meters in an .obj.
                     A .glb is always in meters
  --texture-size N   4k (default), 8k for a hero, 2k or 1k for crowds, or how many pixels each
                     side has, from 16 to 8192
  --strict           Fail if anything in a creature cannot be read, instead of leaving it out

Many variants of a single creature:

  --variants FILE    Export every row of a table instead, named after the row. It is
                     name,SLIDER,SLIDER... with a line for each variant, or JSON:
                     [{\"name\": \"a\", \"SLIDER\": 0.5}, ...]. With - it comes from another program

With --out-dir, what has not changed since the last time is skipped.

  --rebuild          Make everything again
  --jobs N           How many to work on at once. More take more memory";

/// How far a bone can be turned at rest before an animation from another variant shows it.
const TURNED: f32 = 0.5;

struct Job {
    from: PathBuf,
    /// What to call it in messages.
    called: String,
    /// The name that goes in the file.
    name: String,
    to: PathBuf,
    changes: Changes,
}

/// What goes for all jobs.
struct Run {
    /// The game it all goes to.
    project: Option<Project>,
    settings: Settings,
    strict: bool,
    /// Whether to write down what was exported, so that it can be skipped the next time.
    notes: bool,
    /// Whether to make it all again anyway.
    rebuilds: bool,
}

pub fn run(args: Vec<String>) -> Result<(), Problem> {
    let mut args = args.into_iter();
    let mut named = Vec::new();
    let mut changes = Changes::default();
    let mut settings = Settings::default();
    let (mut out, mut folder, mut format, mut strict) = (None, None, None, false);
    let (mut lod, mut table, mut rebuild, mut at_once) = (None, None, false, None);
    let mut project = None;
    while let Some(flag) = args.next() {
        let mut value = || value(&flag, &mut args);
        match &*flag {
            "--out" => out = Some(PathBuf::from(value()?)),
            "--out-dir" => folder = Some(PathBuf::from(value()?)),
            "--format" => format = Some(value()?),
            "--set" => changes.sliders.push(slider(&flag, &value()?)?),
            "--fat" => changes.fat = Some(fat(&value()?)?),
            "--layers" => settings.in_layers = true,
            "--unreal" => settings.for_unreal = true,
            "--send-to" => {
                let there = Project::open(Path::new(&value()?));
                project = Some(there.map_err(|error| error.to_string())?);
            }
            "--lod" => lod = Some(number::<usize>(&flag, &value()?)?),
            "--texture-size" => {
                let asked = value()?.to_lowercase();
                settings.side = match asked.strip_suffix('k') {
                    Some(thousands) => 1024 * number::<usize>(&flag, thousands)?.min(1024),
                    None => number(&flag, &asked)?,
                }
            }
            "--unit" => settings.size.unit = Some(unit(&value()?)?),
            "--strict" => strict = true,
            "--variants" => table = Some(PathBuf::from(value()?)),
            "--rebuild" => rebuild = true,
            "--jobs" => at_once = Some(number::<NonZero<usize>>(&flag, &value()?)?.get()),
            _ if flag.starts_with('-') => return Err(format!("unknown option {flag:?}").into()),
            _ => named.push(flag.into()),
        }
    }
    if !(16..=8192).contains(&settings.side) {
        return Err("--texture-size goes from 16 to 8192, or from 1k to 8k"
            .to_owned()
            .into());
    }
    if out.is_some() && (folder.is_some() || format.is_some()) {
        let problem = "--out names the whole file, so leave out --out-dir and --format";
        return Err(problem.to_owned().into());
    }
    if project.is_some()
        && (out.is_some() || folder.is_some() || format.is_some() || settings.in_layers)
    {
        let problem = "--send-to picks the files itself, so leave out --out, --out-dir, --format \
                       and --layers";
        return Err(problem.to_owned().into());
    }
    let own = out
        .clone()
        .or(project.as_ref().map(|project| project.file("any")));
    let ending = match own {
        Some(own) => own.extension().unwrap_or_default().to_string_lossy().into(),
        None => format.unwrap_or("fbx".into()),
    };
    let ending = ending.to_lowercase();
    if !["fbx", "glb", "obj"].contains(&&*ending) {
        return Err("a mesh is an .fbx, a .glb or an .obj file"
            .to_owned()
            .into());
    }
    if settings.for_unreal && ending != "fbx" {
        return Err("--unreal makes an .fbx".to_owned().into());
    }
    if ending == "glb" && settings.size.unit.is_some() {
        return Err("a .glb is always in meters, so leave out --unit"
            .to_owned()
            .into());
    }
    if let Some(project) = &project {
        settings = project.settings(settings);
    }
    if let Some(lod) = lod {
        if ending == "fbx" {
            return Err("an .fbx has all levels of detail, so leave out --lod"
                .to_owned()
                .into());
        }
        if lod > 2 {
            return Err("--lod goes from 0 to 2".to_owned().into());
        }
        settings.version = lod;
    }

    let from = creatures(named)?;
    if out.is_some() && from.len() > 1 {
        let problem = "--out is for a single creature. Use --out-dir for several";
        return Err(problem.to_owned().into());
    }
    let called = |path: &Path| {
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into()
    };
    let to = |from: &Path, name: &str| {
        if let Some(project) = &project {
            return project.file(name);
        }
        let file = format!("{name}.{ending}");
        match (&out, &folder) {
            (Some(out), _) => out.clone(),
            (None, Some(folder)) => folder.join(file),
            (None, None) => from.with_file_name(file),
        }
    };
    let fitting = |called: String| match &project {
        Some(_) => engines::name(&called),
        None => called,
    };
    let jobs: Vec<Job> = if let Some(table) = &table {
        if out.is_some() {
            return Err("--variants needs --out-dir, not --out".to_owned().into());
        }
        let [from] = &from[..] else {
            return Err("--variants is for a single creature".to_owned().into());
        };
        let variants = variants::read(table)?.into_iter();
        let job = |variant: variants::Variant| {
            let mut changes = changes.clone();
            changes.sliders.extend(variant.sliders);
            let name = fitting(variant.name.clone());
            Job {
                from: from.clone(),
                called: variant.name,
                to: to(from, &name),
                name,
                changes,
            }
        };
        variants.map(job).collect()
    } else {
        let job = |from: PathBuf| {
            // The same name that the window gives it.
            let name = fitting(called(&from));
            Job {
                called: from.display().to_string(),
                to: to(&from, &name),
                name,
                from,
                changes: changes.clone(),
            }
        };
        from.into_iter().map(job).collect()
    };
    let mut taken = HashMap::new();
    for job in &jobs {
        // Some disks take `Imp` and `imp` for the same file.
        let to = job.to.to_string_lossy().to_lowercase();
        if let Some(other) = taken.insert(to, &job.called) {
            let to = job.to.display();
            return Err(format!("{other} and {} would both become {to}", job.called).into());
        }
    }
    if let (Some(table), Some(job)) = (&table, jobs.first()) {
        // Said once, and not for every variant.
        let names = jobs.iter().flat_map(|job| &job.changes.sliders);
        if let Err(error) = has_sliders(&job.from, names.map(|(name, _)| &**name)) {
            complain(&table.display().to_string(), &error.to_string());
            return Err(Problem::Failed);
        }
    }
    if let Some(project) = &project
        && project.prepare().map_err(|error| error.to_string())?
    {
        println!(
            "The Flesh Carver plugin in the project is new or has changed. If {} is open, \
             restart it once.",
            project.kind().name()
        );
    }
    let run = Run {
        project,
        settings,
        strict,
        notes: folder.is_some(),
        rebuilds: rebuild,
    };
    // One creature keeps about three or four cores busy.
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    let at_once = at_once.unwrap_or(1 + cores / 4).min(jobs.len());
    let skeletons = run_all(&jobs, &run, at_once);
    let failed = skeletons
        .iter()
        .filter(|skeleton| skeleton.is_none())
        .count();
    if table.is_some() && ending != "obj" {
        let named = jobs.iter().map(|job| &*job.called).zip(&skeletons);
        let made: Vec<_> = named
            .filter_map(|(name, s)| Some((name, s.as_ref()?)))
            .collect();
        let is_same = compare(&made);
        if strict && !is_same {
            return Err(Problem::Failed);
        }
    }
    if failed > 0 {
        Err(Problem::Failed)
    } else {
        Ok(())
    }
}

fn has_sliders<'a>(from: &Path, names: impl Iterator<Item = &'a str>) -> Result<(), Failure> {
    let has = Document::open(from)?.sliders();
    let mut missing: Vec<&str> = names
        .filter(|name| !has.iter().any(|has| has == name))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    if missing.is_empty() {
        return Ok(());
    }
    let has = if has.is_empty() {
        "none".into()
    } else {
        has.join(", ")
    };
    let missing = missing.join(", ");
    Err(format!("the creature has no slider {missing}. Its sliders: {has}").into())
}

/// Does some jobs at once, and tells about each when it is done. Returns the skeletons in the
/// order of the jobs, without those of jobs that failed.
fn run_all(jobs: &[Job], run: &Run, at_once: usize) -> Vec<Option<Skeleton>> {
    let start = Instant::now();
    let mut skeletons: Vec<Option<Skeleton>> = jobs.iter().map(|_| None).collect();
    let next = Mutex::new(jobs.iter().enumerate());
    let (done, results) = mpsc::channel();
    let mut skipped = 0;
    thread::scope(|scope| {
        for _ in 0..at_once {
            let (done, next) = (done.clone(), &next);
            scope.spawn(move || {
                loop {
                    let job = next.lock().ok().and_then(|mut next| next.next());
                    let Some((index, job)) = job else {
                        break;
                    };
                    let result = one(job, run).map_err(|error| error.to_string());
                    if done.send((index, result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(done);
        for (count, (index, result)) in (1..).zip(&results) {
            let called = &jobs[index].called;
            let place = match jobs.len() {
                1 => String::new(),
                all => format!("[{count}/{all}] "),
            };
            match result {
                Ok((told, skeleton)) => {
                    skipped += usize::from(told.is_none());
                    let told = told.unwrap_or("nothing has changed".into());
                    println!("{place}{called}: {told}");
                    skeletons[index] = Some(skeleton);
                }
                Err(problem) => complain(called, &problem),
            }
        }
    });
    if jobs.len() > 1 {
        let made = skeletons.iter().flatten().count() - skipped;
        let failed = jobs.len() - made - skipped;
        println!(
            "{made} exported, {skipped} had not changed, {failed} failed, in {:.0} seconds",
            start.elapsed().as_secs_f32()
        );
    }
    skeletons
}

/// Returns what to tell, or none if there was nothing to do.
/// Exports a copy of a creature for a plugin.
pub fn copy(from: &Path, changes: Changes, name: &str, to: &Path) -> Result<(), String> {
    let job = Job {
        from: from.into(),
        called: name.into(),
        name: name.into(),
        to: to.into(),
        changes,
    };
    let run = Run {
        project: None,
        settings: Settings::default(),
        strict: true,
        notes: false,
        rebuilds: true,
    };
    one(&job, &run)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn one(job: &Job, run: &Run) -> Result<(Option<String>, Skeleton), Failure> {
    // Before anything is changed, so that all variants of a file have the same bones.
    let original = Document::open(&job.from)?;
    let document = open(&job.from, &job.changes, run.strict)?;
    let documents = [&original, &document];
    let mut settings = run.settings;
    settings.size.scale = document.scale() as f32;
    let key = ledger::key(&job.name, documents, &job.changes, &settings);
    if run.notes
        && !run.rebuilds
        && let Some(entry) = ledger::find(&job.to, &key)
    {
        return Ok((None, entry.skeleton));
    }
    let mut studio = ready(document, &job.changes)?;
    let floor = studio.standing_on();
    if let Some(folder) = job.to.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("cannot make {}: {error}", folder.display()))?;
    }
    if let Some(project) = &run.project {
        project.hold(&job.name)?;
    }
    let exported = export(
        &job.name,
        studio.shown_armature(),
        original.original().as_ref(),
        &studio.resting_flesh(),
        studio.moves(),
        Some(&floor),
        studio.strokes(),
        studio.masks(),
        &job.to,
        &settings,
        &|_| {},
    )
    .map_err(|error| format!("cannot export to {}: {error}", job.to.display()))?;
    if let Some(project) = &run.project {
        project.release(&job.name, &exported.moves)?;
    }
    if run.notes {
        ledger::note(&job.to, key, &exported);
    }
    Ok((Some(exported.told), exported.skeleton))
}

/// Tells where the skeletons of variants differ from the first, which keeps them from sharing
/// animations. Returns whether all have the same bones and shapes.
fn compare(made: &[(&str, &Skeleton)]) -> bool {
    let Some(((first, reference), others)) = made.split_first() else {
        return true;
    };
    let mut is_same = true;
    let mut turned: Vec<(&str, f32)> = Vec::new();
    for (name, skeleton) in others {
        let bones = |s: &Skeleton| -> Vec<_> {
            s.bones.iter().map(|b| (b.name.clone(), b.parent)).collect()
        };
        for (what, differs) in [
            ("bones", bones(skeleton) != bones(reference)),
            ("shapes", skeleton.shapes != reference.shapes),
        ] {
            if differs {
                is_same = false;
                eprintln!(
                    "{name}: its {what} are not those of {first}, so animations will not fit both"
                );
            }
        }
        for (bone, usual) in skeleton.bones.iter().zip(&reference.bones) {
            let [turn, usual] = [bone, usual].map(|bone| Quat::from_array(bone.turn));
            let by = turn.angle_between(usual).to_degrees();
            match turned.iter_mut().find(|(name, _)| *name == bone.name) {
                _ if by < TURNED || bone.name.is_empty() => {}
                Some((_, most)) => *most = most.max(by),
                None => turned.push((&bone.name, by)),
            }
        }
    }
    if is_same {
        println!("All variants have the same {} bones", reference.bones.len());
    }
    turned.sort_by(|a, b| b.1.total_cmp(&a.1));
    if !turned.is_empty() {
        let most: Vec<_> = turned
            .iter()
            .take(5)
            .map(|(n, by)| format!("{n} by {by:.0}"))
            .collect();
        eprintln!(
            "{} bones are turned at rest in some variants, the most: {} degrees. An animation \
             made for one variant turns them back in the others, unless the engine adds it to \
             the rest pose",
            turned.len(),
            most.join(", ")
        );
    }
    is_same
}
