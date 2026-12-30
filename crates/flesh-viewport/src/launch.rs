//! What the program does with the words after its name: opens a window, or draws, times or
//! exports a creature without one.

use std::{error::Error, path::PathBuf, process::ExitCode};

use flesh_kernel::{Vec3, light};

use crate::{
    Anatomy, Frame, Gpu, Ground, Light, Lock, OrbitCamera, Renderer, Studio, Tool, app, bench,
    dragon, export, fat_ogre, many_knees, save_image,
    shelf::{self, Creature},
    snapshot,
};

const USAGE: &str = "\
Usage: flesh-carver [CREATURE.flesh] [options]
       flesh-carver COMMAND ...

Opens a window with everything in it: start a creature, open one, and pick a tool
from the bar on the left. Naming a file skips the first question. One that does not
exist yet starts out as a bare torso.

  --set NAME=VALUE Move one of the creature's sliders. Can be repeated
  --shot FILE.png  Write an image instead of opening a window
  --bench          Time how fast it draws, poses and sculpts instead, for a full window on
                   a dense screen unless --size says otherwise. Saves nothing
  --export FILE    Write a mesh instead: .fbx with bones for Blender and game engines,
                   or .obj with the quads alone
  --layers         With --export: bones and flesh in a file each
  --knees N        Take something that crawls on N legs instead of a creature of yours.
                   It is for timing. Only for an image
  --ogre           The same with a fat ogre, seen from so close that it fills the image
  --dragon N       The same with a dragon of about N parts
  --size WxH       Image size (default 1600x1000)
  --yaw DEGREES    Camera angle around the creature
  --pitch DEGREES  Camera angle above it
  --zoom FACTOR    2 is twice as close
  --bend DEGREES   Close the sample arm's elbow, or open it if negative
  --move NAME@N    Show frame N of one of its moves. Without @N, each frame becomes an
                   image, with its number in the name. Only for --shot
  --veins PATTERN  Grows veins by the pattern of this number. Only for an image
  --fat AMOUNT     From -1, skin and bones, to 1, plump. Only for an image
  --tight AMOUNT   How tight its skin is, from 0 to 1
  --clay COLOR     Make all that nobody painted of clay in this color, such as 808080
  --floor HEIGHT   Puts a level floor there, in meters. Only for --shot and --bench
  --jiggle AMOUNT  How loose its flesh is, from 0 to 1. Only for --bench
  --mask NAME      Show one of its masks. Only for an image
  --trial-hair N   Hang this many strands of hair on it. Only for an image
  --no-bones       Hide the armature lines
  --depth LAYER    Start this deep in the body, such as bones or skin
  --ground         Show the grid under the creature in an image
  --follow-light   Light an image from beside the camera, as in the window. Otherwise the
                   light always comes from above the creature's front

Nothing is saved until you press Save. It all goes in the .flesh file: the shape, and
the scars and the pose below it.";

struct Options {
    creature: Option<PathBuf>,
    sliders: Vec<(String, f64)>,
    shot: Option<PathBuf>,
    export: Option<PathBuf>,
    in_layers: bool,
    bench: bool,
    knees: Option<usize>,
    ogre: bool,
    dragon: Option<usize>,
    size: Option<[u32; 2]>,
    view: View,
    bend: f32,
    /// A move, and which frame of it.
    moves: Option<(String, Option<u32>)>,
    fat: Option<f32>,
    veins: Option<u32>,
    jiggle: Option<f32>,
    tight: Option<f32>,
    clay: Option<Vec3>,
    floor: Option<f32>,
    mask: Option<String>,
    trial_hair: u32,
    show_bones: bool,
    depth: Anatomy,
    shows_ground: bool,
    light_follows: bool,
}

/// Changes to the camera's starting view.
#[derive(Default)]
struct View {
    yaw: Option<f32>,
    pitch: Option<f32>,
    zoom: f32,
}

impl Options {
    /// Returns `None` when the user asked for help.
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Self>, String> {
        let mut options = Self {
            creature: None,
            sliders: Vec::new(),
            shot: None,
            export: None,
            in_layers: false,
            bench: false,
            knees: None,
            ogre: false,
            dragon: None,
            size: None,
            view: View::default(),
            bend: 0.0,
            moves: None,
            fat: None,
            veins: None,
            jiggle: None,
            tight: None,
            clay: None,
            floor: None,
            mask: None,
            trial_hair: 0,
            show_bones: true,
            depth: Anatomy::default(),
            shows_ground: false,
            light_follows: false,
        };
        while let Some(flag) = args.next() {
            let mut value = || args.next().ok_or(format!("{flag} needs a value"));
            let number = |text: String| match text.parse::<f32>() {
                Ok(n) if n.is_finite() => Ok(n),
                _ => Err(format!("{flag} needs a number, not {text:?}")),
            };
            match flag.as_str() {
                "-h" | "--help" => return Ok(None),
                "--shot" => options.shot = Some(value()?.into()),
                "--export" => options.export = Some(value()?.into()),
                "--layers" => options.in_layers = true,
                "--bench" => options.bench = true,
                "--ogre" => options.ogre = true,
                "--dragon" => {
                    let text = value()?;
                    let parts = text.parse().ok().filter(|n| (200..=5000).contains(n));
                    let parts =
                        parts.ok_or(format!("--dragon goes from 200 to 5000, not {text:?}"))?;
                    options.dragon = Some(parts);
                }
                "--knees" => {
                    let text = value()?;
                    let knees = text.parse().ok().filter(|n| (1..=500).contains(n));
                    let knees = knees.ok_or(format!("--knees goes from 1 to 500, not {text:?}"))?;
                    options.knees = Some(knees);
                }
                "--size" => {
                    let text = value()?;
                    let size = text
                        .split_once('x')
                        .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
                        .ok_or(format!("--size needs WIDTHxHEIGHT, not {text:?}"))?;
                    options.size = Some(size);
                }
                "--yaw" => options.view.yaw = Some(number(value()?)?.to_radians()),
                "--pitch" => {
                    let pitch = number(value()?)?.clamp(-89.0, 89.0);
                    options.view.pitch = Some(pitch.to_radians());
                }
                "--zoom" => {
                    let factor = number(value()?)?;
                    if factor <= 0.0 {
                        return Err("--zoom must be above 0".into());
                    }
                    options.view.zoom += factor.ln();
                }
                "--bend" => options.bend = number(value()?)?.to_radians(),
                "--move" => {
                    let text = value()?;
                    options.moves = Some(match text.split_once('@') {
                        None => (text, None),
                        Some((name, frame)) => {
                            let wrong = || format!("--move needs NAME or NAME@FRAME, not {text:?}");
                            let frame = frame.parse().map_err(|_| wrong())?;
                            (name.to_owned(), Some(frame))
                        }
                    });
                }
                "--veins" => options.veins = Some(number(value()?)? as u32),
                "--fat" => options.fat = Some(number(value()?)?),
                "--tight" => options.tight = Some(number(value()?)?),
                "--clay" => {
                    let text = value()?;
                    let hex = text.trim_start_matches('#');
                    let color = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6);
                    let color = color.ok_or_else(|| {
                        format!("--clay needs a color like #808080, not {text:?}")
                    })?;
                    let [_, red, green, blue] = color.to_be_bytes().map(|v| f32::from(v) / 255.0);
                    options.clay = Some(light(Vec3::new(red, green, blue)));
                }
                "--floor" => options.floor = Some(number(value()?)?),
                "--jiggle" => options.jiggle = Some(number(value()?)?),
                "--mask" => options.mask = Some(value()?),
                "--trial-hair" => {
                    let text = value()?;
                    let strands = text.parse();
                    options.trial_hair = strands
                        .map_err(|_| format!("--trial-hair needs a whole number, not {text:?}"))?;
                }
                "--depth" => {
                    let text = value()?;
                    let is_it = |what: &Anatomy| what.label().eq_ignore_ascii_case(&text);
                    let depth = Anatomy::ALL.into_iter().find(is_it);
                    options.depth = depth.ok_or(format!("there is no layer {text:?}"))?;
                }
                "--no-bones" => options.show_bones = false,
                "--follow-light" => options.light_follows = true,
                "--ground" => options.shows_ground = true,
                "--set" => {
                    let text = value()?;
                    let slider = text
                        .split_once('=')
                        .and_then(|(name, at)| Some((name.to_owned(), at.parse().ok()?)))
                        .filter(|(_, at): &(_, f64)| at.is_finite())
                        .ok_or(format!("--set needs NAME=VALUE, not {text:?}"))?;
                    options.sliders.push(slider);
                }
                _ if flag.starts_with('-') || options.creature.is_some() => {
                    return Err(format!("unknown option {flag:?}"));
                }
                _ => options.creature = Some(flag.into()),
            }
        }
        Ok(Some(options))
    }

    /// Whoever double-clicked a file sees no terminal, so the window has to say what is wrong
    /// with it. It asks what to work on instead.
    fn explain_in_window(&self, error: Box<dyn Error>) -> Result<Creature, Box<dyn Error>> {
        let wants_window = self.shot.is_none() && self.export.is_none() && !self.bench;
        let Some(path) = self.creature.as_ref().filter(|_| wants_window) else {
            return Err(error);
        };
        let told = format!("{} cannot be opened: {error}", shelf::name(path));
        eprintln!("flesh-carver: {told}");
        let mut arm = Creature::demo_quickly();
        arm.notices.push(told);
        Ok(arm)
    }
}

/// Does what `args` ask for. A window opens with the creature, and where to look at it from. `more_usage` goes below the help.
pub fn run(
    args: impl Iterator<Item = String>,
    more_usage: &str,
    open_window: impl FnOnce(Creature, OrbitCamera) -> Result<(), Box<dyn Error>>,
) -> ExitCode {
    let options = match Options::parse(args) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{USAGE}\n\n{more_usage}");
            return ExitCode::SUCCESS;
        }
        Err(problem) => {
            eprintln!("{problem}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let loaded = load(&options).or_else(|error| options.explain_in_window(error));
    match loaded.and_then(|creature| start(creature, options, open_window)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("flesh-carver: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Builds the creature the options name, and prints what had to be left out.
fn load(options: &Options) -> Result<Creature, Box<dyn Error>> {
    let dummy = match (options.knees, options.dragon, options.ogre) {
        (Some(knees), None, false) => Some(many_knees(knees)),
        (None, Some(parts), false) => Some(dragon(parts)),
        (None, None, true) => Some(fat_ogre()),
        (None, None, false) => None,
        _ => return Err("only one of --knees, --ogre and --dragon".into()),
    };
    if let Some(dummy) = dummy {
        if options.creature.is_some() || !options.bench && options.shot.is_none() {
            return Err(
                "--knees, --ogre and --dragon need --bench or --shot, and no creature".into(),
            );
        }
        return Ok(Creature {
            studio: Studio::new(dummy),
            path: None,
            is_new: true,
            notices: Vec::new(),
            is_sample: true,
        });
    }
    let Some(path) = &options.creature else {
        if !options.sliders.is_empty() {
            return Err("--set needs a creature file".into());
        }
        let mut arm = Creature::demo_quickly();
        arm.studio.set_bend(options.bend);
        return Ok(arm);
    };
    let creature = Creature::open(path, &options.sliders)?;
    for notice in &creature.notices {
        eprintln!("{notice}");
    }
    Ok(creature)
}

fn start(
    mut creature: Creature,
    options: Options,
    open_window: impl FnOnce(Creature, OrbitCamera) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    if options.export.is_some() || options.shot.is_some() {
        creature.studio.finish_clay();
    }
    if options.shot.is_some() {
        creature.studio.finish_tint();
    }
    if let Some(path) = &options.export {
        if let Some(fat) = options.fat {
            creature.studio.set_fat(fat);
        }
        let name = creature.path.as_deref().map_or("arm".into(), shelf::name);
        let floor = creature.studio.standing_on();
        println!(
            "{}",
            export::export(
                &name,
                creature.studio.shown_armature(),
                creature.studio.original().as_ref(),
                &creature.studio.resting_flesh(),
                creature.studio.moves(),
                Some(&floor),
                creature.studio.strokes(),
                creature.studio.masks(),
                path,
                &export::Settings {
                    in_layers: options.in_layers,
                    size: crate::Size {
                        scale: creature.studio.scale(),
                        unit: None,
                    },
                    ..Default::default()
                },
                &|_| {},
            )?
            .told
        );
        return Ok(());
    }
    let mut camera = app::first_view(&creature.studio, creature.is_new && !creature.is_sample);
    camera.yaw = options.view.yaw.unwrap_or(camera.yaw);
    camera.pitch = options.view.pitch.unwrap_or(camera.pitch);
    camera.zoom(options.view.zoom);
    if let Some(height) = options.floor {
        creature
            .studio
            .set_floor(flesh_kernel::Floor::level(height));
        creature.studio.release_floor();
    }
    if options.ogre {
        // Its belly, from so close that there is nothing else.
        camera.zoom(1.4);
    }
    if options.dragon.is_some() {
        // All of it would be a thin line.
        camera.zoom(1.2);
    }
    if let Some(tight) = options.tight {
        creature.studio.set_tight(tight);
        creature.studio.release_fat();
        creature.studio.finish_clay();
    }
    if let Some(clay) = options.clay {
        creature.studio.set_clay(clay);
        creature.studio.finish_hide();
    }
    if let Some(jiggle) = options.jiggle {
        creature.studio.set_jiggle(jiggle);
        creature.studio.release_fat();
    }
    creature.studio.set_depth(options.depth);
    if options.depth.is_bare() {
        creature.studio.finish_clay();
    }
    if options.bench {
        let gpu = Gpu::open(&wgpu::Instance::default(), None)?;
        let size = options.size.unwrap_or([2560, 1600]);
        print!("{}", bench(&gpu, &mut creature.studio, camera, size)?);
        return Ok(());
    }
    let Some(path) = &options.shot else {
        return open_window(creature, camera);
    };
    if let Some(fat) = options.fat {
        creature.studio.set_fat(fat);
    }
    if let Some(seed) = options.veins {
        let look = creature.studio.vein_look();
        creature.studio.tune_veins(crate::Veins { seed, ..look });
        creature.studio.grow_veins();
        creature.studio.finish_clay();
    }
    creature.studio.finish_hide();
    creature.studio.finish_hair();
    creature.studio.press_flat();
    if let Some(name) = &options.mask {
        let mut masks = creature.studio.masks().iter();
        let mask = masks.position(|mask| *mask.name == **name);
        let mask = mask.ok_or_else(|| format!("there is no mask {name:?}"))?;
        creature.studio.pick_mask(mask);
        creature.studio.show_masks(true);
    }
    let gpu = Gpu::open(&wgpu::Instance::default(), None)?;
    let frame = Frame {
        camera,
        size: options.size.unwrap_or([1600, 1000]),
        samples: 3,
        show_bones: options.show_bones,
        bone_strength: 1.0,
        lit_bone: None,
        hot_handle: None,
        tool: Tool::Stretch,
        ground: options
            .shows_ground
            .then(|| Ground::on(creature.studio.standing_on(), creature.studio.flesh())),
        light: match options.light_follows {
            true => Light::following(&camera),
            false => Light::default(),
        },
    };
    if let Ok(views) = std::env::var("VIEWS") {
        let mut renderer = Renderer::new(&gpu, crate::SNAPSHOT, &creature.studio);
        renderer.load(&gpu, &creature.studio);
        for line in std::fs::read_to_string(views)?.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let n: Vec<f32> = parts[1..].iter().map(|x| x.parse().unwrap()).collect();
            let camera = OrbitCamera {
                yaw: n[0].to_radians(),
                pitch: n[1].to_radians(),
                distance: n[2],
                target: glam::Vec3::new(n[3], n[4], n[5]),
            };
            let frame = Frame {
                camera,
                size: [n[6] as u32, n[7] as u32],
                samples: 1,
                light: Light::following(&camera),
                ..frame
            };
            let from = std::time::Instant::now();
            save_image(
                &gpu,
                &renderer,
                &frame,
                &path.with_file_name(format!("{}.png", parts[0])),
            )?;
            println!(
                "{}: {:?} in all, longest piece {} ms",
                parts[0],
                from.elapsed(),
                crate::renderer::LONGEST.swap(0, std::sync::atomic::Ordering::Relaxed)
            );
        }
        return Ok(());
    }
    let locks = match options.trial_hair {
        0 => Vec::new(),
        strands => Lock::trial(creature.studio.flesh(), 120, strands),
    };
    let Some((name, at)) = &options.moves else {
        snapshot(&gpu, &creature.studio, &frame, &locks, path)?;
        println!(
            "longest piece {} ms",
            crate::renderer::LONGEST.load(std::sync::atomic::Ordering::Relaxed)
        );
        return Ok(());
    };
    let frames = creature.studio.find_move(name).map(|it| it.frames);
    let frames = frames.ok_or_else(|| format!("there is no move {name:?}"))?;
    creature.studio.stand(name, 0);
    creature.studio.finish_take();
    if let Some(at) = at {
        creature.studio.stand(name, *at);
        creature.studio.press_flat();
        return snapshot(&gpu, &creature.studio, &frame, &locks, path);
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut renderer = Renderer::for_pictures(&gpu, &creature.studio);
    for at in 0..frames {
        creature.studio.stand(name, at);
        creature.studio.press_flat();
        renderer.load(&gpu, &creature.studio);
        let path = path.with_file_name(format!("{stem}_{at:04}.png"));
        save_image(&gpu, &renderer, &frame, &path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_file_opens_the_window_and_says_so() {
        let path = std::env::temp_dir().join(format!("broken-{}.flesh", std::process::id()));
        std::fs::write(&path, "not a creature (((").unwrap();
        let file = path.to_str().unwrap().to_owned();
        let mut told = None;
        let window = |creature, camera| {
            let mut app = app::start(creature, camera);
            // The sample gets ready meanwhile, which must not wipe it away.
            app.wait_for_creature();
            told = app.desk().message.map(str::to_owned);
            app.act(crate::desk::Action::Demo);
            assert_eq!(app.desk().message, None);
            Ok(())
        };
        let _ = run([file.clone()].into_iter(), "", window);
        assert!(told.unwrap().contains("cannot be opened"));

        // A script has to learn of it, though.
        let shot = [file, "--shot".into(), "never.png".into()];
        let ended = run(shot.into_iter(), "", |_, _| panic!("it opened a window"));
        assert_ne!(ended, ExitCode::SUCCESS);
        std::fs::remove_file(path).unwrap();
    }
}
