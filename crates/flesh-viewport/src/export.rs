//! Handing creatures to other tools.

use std::{
    error::Error,
    ffi::OsStr,
    fs::{self, File},
    io::{self, BufWriter},
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    thread,
};

use flesh_creature::MaskLabel;
use flesh_kernel::{Armature, Cuts, Field, Finish, Floor, Mask, Move, Scar};
use flesh_mesh::{
    Coats, Inside, Layer, Model, Print, Size, Solid, Texture, Undercoat, bake, unreal_file,
    write_fbx, write_glb, write_obj, write_unity_fbx, write_unreal_fbx,
};
use serde::{Deserialize, Serialize};

use crate::hair_strips::{BUDGETS, Growth, feather_bones, strands, strips};

/// How many textures are written at the same time.
const PACKERS: usize = 3;

/// How many pixels most textures have along each side.
pub const NORMAL: usize = 4096;
/// The same for a creature that fills the screen.
pub const HERO: usize = 8192;
/// Sizes for crowds and small devices.
pub const SMALLER: [usize; 2] = [2048, 1024];

/// The most for pictures of hair. Many strips share them.
const HAIR: usize = 2048;

/// What to say to that.
pub const TEXTURES: &str = "With its bones, every level of detail and its textures. Larger ones show \
                            finer sculpting up close, and take longer to make.";

/// What the artist picks before an export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Parcel {
    pub in_layers: bool,
    #[serde(default)]
    pub for_unreal: bool,
    /// How many pixels the textures have along each side.
    pub side: usize,
}

impl Parcel {
    /// What to call it when the artist is asked how it should be.
    pub fn title(&self) -> &'static str {
        match (self.for_unreal, self.in_layers) {
            (true, _) => "Export for Unreal",
            (false, true) => "Export bones and flesh apart",
            (false, false) => "Export whole creature",
        }
    }
}

/// What to write, and how fine.
#[derive(Clone, Copy, Debug, Hash)]
pub struct Settings {
    /// A file for each layer, named after the one that was asked for.
    pub in_layers: bool,
    /// Makes an `.fbx` that can be dropped into Unreal with nothing to set.
    pub for_unreal: bool,
    /// The same for our plugin in Unity.
    pub for_unity: bool,
    /// Our plugin in Unreal looks after the textures, so the `.fbx` doesn't name them.
    pub is_sent: bool,
    /// Which level of detail an `.obj` or a `.glb` has, from 0, the finest, to 2. An `.fbx` has them all.
    pub version: usize,
    /// How many times larger the real creature is, and the unit of the file.
    pub size: Size,
    /// How many pixels the textures have along each side.
    pub side: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            in_layers: false,
            for_unreal: false,
            for_unity: false,
            is_sent: false,
            version: 0,
            size: Size::default(),
            side: NORMAL,
        }
    }
}

/// What a creature has that does not go into an `.obj`, in words for the artist.
/// `None` if all of it goes along.
pub fn left_behind(scars: &[Vec<Scar>]) -> Option<&'static str> {
    let shown = || scars.iter().flatten().filter(|scar| scar.is_visible());
    let has_hair = shown().any(|scar| scar.hair().is_some());
    let has_feathers = shown().any(|scar| scar.row().is_some());
    match (has_hair, has_feathers) {
        (true, true) => Some("An .obj leaves the hair and feathers out."),
        (true, false) => Some("An .obj leaves the hair out."),
        (false, true) => Some("An .obj leaves the feathers out."),
        (false, false) => None,
    }
}

/// Hears what is being done, in words for the artist, while a creature is written.
pub type Hears<'a> = &'a (dyn Fn(String) + Sync);

/// What came of an export.
#[derive(Clone, Debug)]
pub struct Exported {
    /// What to tell the artist.
    pub told: String,
    pub files: Vec<PathBuf>,
    pub moves: Vec<Played>,
    pub skeleton: Skeleton,
}

/// A move that went along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Played {
    pub name: String,
    /// Whether it goes on and on.
    pub loops: bool,
}

/// What an animation has to fit. Creatures can share their animations if this is the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Skeleton {
    /// Parents come before their children.
    pub bones: Vec<Bone>,
    /// The names of the shapes that go with bends.
    pub shapes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    /// How it is turned at rest, relative to its parent: a quaternion, w last.
    pub turn: [f32; 4],
}

impl Skeleton {
    fn of(model: &Model) -> Self {
        let bones = model.joints.iter().map(|joint| {
            let parent = joint.parent.map(|parent| model.joints[parent].turn);
            let turn = parent.map_or(joint.turn, |parent| parent.inverse() * joint.turn);
            Bone {
                name: joint.name.clone(),
                parent: joint.parent,
                turn: turn.to_array(),
            }
        });
        Self {
            bones: bones.collect(),
            shapes: model.bends.iter().map(|bend| bend.name.clone()).collect(),
        }
    }
}

fn painted(flesh: &Field, label: &MaskLabel, scars: &[Vec<Scar>], before: Option<Mask>) -> Mask {
    let mut mask = before.unwrap_or_else(|| Mask::new(label.name.clone(), flesh));
    mask.follow(flesh, scars);
    mask
}

/// What the masks and strokes of a creature at rest make it look like. It is quicker with what
/// they made of it a moment `before`.
pub(crate) fn coats(
    flesh: &Field,
    masks: &[MaskLabel],
    scars: &[Vec<Scar>],
    before: Coats,
) -> Coats {
    let known: Vec<Mask> = before
        .painted
        .into_iter()
        .map(|layer| layer.paint)
        .collect();
    // Clay of sliders is not in there.
    let is_all = scars.iter().flatten().all(|scar| scar.slider().is_none());
    let clay = flesh.coat().filter(|_| is_all).map(|coat| &**coat.clay());
    let outside: Vec<&MaskLabel> = masks
        .iter()
        .filter(|label| label.inside.is_none() && !label.is_solid())
        .collect();
    let shows = |label: &MaskLabel| {
        let is_seen = !label.is_hidden && label.strength > 0;
        is_seen && label.finish.is_some()
    };
    // One that does not show itself still leads the one above it.
    let is_needed = |i: usize| {
        let above = outside[i + 1..].iter().take_while(|label| label.follows());
        let mut above = above.copied();
        shows(outside[i]) || above.any(shows)
    };
    let looks = (0..outside.len()).filter(|i| is_needed(*i)).map(|i| {
        let label = outside[i];
        let strength = if shows(label) { label.strength } else { 0 };
        (label, label.finish.unwrap_or(Finish::SCAR), strength)
    });
    Coats {
        painted: looks
            .map(|(label, finish, strength)| Layer {
                paint: {
                    let known = known.iter().find(|mask| *mask.name() == label.name);
                    painted(flesh, label, scars, known.cloned())
                },
                wiped: Mask::of_wiped(flesh, &label.name, scars),
                finish,
                strength: f32::from(strength) / 100.0,
                blend: label.blend,
                clings: label.clings,
            })
            .collect(),
        sculpted: Mask::of_scars(flesh, scars),
        inside: Inside {
            layers: masks
                .iter()
                .rev()
                .filter(|label| !label.is_hidden)
                .filter_map(|label| Some((label.inside?, label.finish?)))
                .collect(),
            cuts: Cuts::following(flesh, scars, before.inside.cuts, clay),
        },
        shades: *flesh.shades(),
        under: Undercoat::default(),
    }
}

/// Writes a creature for Blender, a game engine or a cloth tool. The ending of the file
/// picks the format. `original` is what it is a [variant](crate::Studio::original) of. An
/// `.fbx` or a `.glb` gets a folder with textures next to it. A new one in the same place replaces it.
#[expect(clippy::too_many_arguments)]
pub fn export(
    name: &str,
    armature: &Armature,
    original: Option<&Armature>,
    flesh: &Field,
    moves: &[Move],
    floor: Option<&Floor>,
    scars: &[Vec<Scar>],
    masks: &[MaskLabel],
    path: &Path,
    settings: &Settings,
    doing: Hears<'_>,
) -> Result<Exported, Box<dyn Error>> {
    doing("Turning flesh into quads".into());
    let mut coats = coats(flesh, masks, scars, Coats::default());
    let masks = masks
        .iter()
        .filter(|mask| mask.exports && mask.inside.is_none());
    let masks: Vec<_> = masks
        .map(|label| painted(flesh, label, scars, None))
        .collect();
    // Without a picture, strips of hair are just planks.
    let is_bare = path
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("obj"));
    let mut growth = Growth::default();
    // Rows that a slider hides still have their bones.
    let mut grown = scars.iter().flatten();
    if !is_bare && grown.any(|scar| scar.hair().is_some() || scar.row().is_some()) {
        doing("Turning hair and feathers into strips".into());
        growth = strips(armature, flesh, scars, BUDGETS, settings.side.min(HAIR));
        coats.under = std::mem::take(&mut growth.under);
        doing("Turning flesh into quads".into());
    }
    let feathers = |posed: &Field| feather_bones(posed, scars);
    if !settings.in_layers {
        let mut model = Model::variant(name, armature, original, flesh)?;
        model.size = settings.size;
        model.add_strips(&growth.strips);
        model.add_moves_with(armature, original, flesh, moves, floor, Some(&feathers));
        let looks = Looks {
            scars,
            masks: &masks,
            coats: &coats,
            hair: &growth.pictures,
        };
        return write(&model, floor, &looks, path, settings, doing);
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let mut layers = Model::layers(name, armature, original, flesh)?;
    for (layer, model) in &mut layers {
        model.size = settings.size;
        if layer == "flesh" {
            model.add_strips(&growth.strips);
        }
        model.add_moves_with(armature, original, flesh, moves, floor, Some(&feathers));
    }
    if layers.len() < 2 {
        return Err("it has nothing hard in it that could be a layer of its own".into());
    }
    let told = layers.iter().map(|(layer, model)| {
        // A creature may come from someone else, and must not pick the folder.
        let layer = layer.replace(|c: char| !c.is_alphanumeric() && c != '-', "_");
        let file = format!("{stem}_{layer}.{ending}");
        let path = path.with_file_name(file);
        let looks = Looks {
            scars,
            masks: &masks,
            coats: &coats,
            hair: if layer == "flesh" {
                &growth.pictures
            } else {
                &[]
            },
        };
        write(model, floor, &looks, &path, settings, doing)
    });
    let mut all = told.collect::<Result<Vec<_>, _>>()?.into_iter();
    let mut first = all.next().expect("there are at least two");
    for layer in all {
        first.told += &format!(" {}", layer.told);
        first.files.extend(layer.files);
    }
    Ok(first)
}

/// Writes a creature as one solid for a resin printer. `flesh` is how it
/// [stands](crate::Studio::standing_flesh). Returns what to tell the artist.
pub fn print(
    flesh: &Field,
    scars: &[Vec<Scar>],
    print: &Print,
    path: &Path,
) -> Result<String, Box<dyn Error>> {
    let solids = Solid::with_strands(flesh, &strands(flesh, scars), print)?;
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut told = if let [solid] = &*solids {
        solid.write_stl(BufWriter::new(File::create(path)?))?;
        format!("Exported {file}")
    } else {
        let folder = write_pieces(&solids, path)?;
        let count = solids.len();
        format!("Exported {count} pieces to {folder}, numbered from the ground up")
    };
    let solid = &solids[0];
    let volume = solids.iter().map(|solid| solid.volume).sum::<f32>();
    told += &format!(
        ", {:.0} mm at its longest, with {:.0} ml of resin",
        print.size,
        volume.max(1.0)
    );
    if solid.drains > 0 {
        told += &format!(" and {} drain holes", solid.drains);
    }
    for notice in &solid.notices {
        told += &format!(". {notice}");
    }
    told.push('.');
    Ok(told)
}

/// Puts each piece in a folder next to where one file would go. Returns its name.
fn write_pieces(solids: &[Solid], path: &Path) -> io::Result<String> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let folder = format!("{stem}_pieces");
    let there = path.with_file_name(&folder);
    fs::create_dir_all(&there)?;
    let file = |i: usize| there.join(format!("{stem}_{i}.stl"));
    for (i, solid) in solids.iter().enumerate() {
        solid.write_stl(BufWriter::new(File::create(file(i + 1))?))?;
    }
    // Those left from last time would not fit.
    let old = (solids.len() + 1..).map(file);
    for old in old.take_while(|old| old.is_file()) {
        fs::remove_file(old)?;
    }
    Ok(folder)
}

/// What textures show.
struct Looks<'a> {
    scars: &'a [Vec<Scar>],
    masks: &'a [Mask],
    coats: &'a Coats,
    /// These are ready.
    hair: &'a [Texture],
}

impl Looks<'_> {
    /// A `.glb` takes how see-through hair is from the color.
    fn see_through(&self) -> Vec<Texture> {
        let mut all = self.hair.to_vec();
        let opacity = self.hair.iter().find(|one| one.shows == "opacity");
        let color = all.iter_mut().find(|one| one.shows == "color");
        if let (Some(opacity), Some(color)) = (opacity, color) {
            let pixels = color.pixels.as_chunks::<3>().0.iter().zip(&opacity.pixels);
            color.pixels = pixels
                .flat_map(|(rgb, a)| [rgb[0], rgb[1], rgb[2], *a])
                .collect();
            color.channels = 4;
        }
        all
    }
}

fn write(
    model: &Model,
    floor: Option<&Floor>,
    looks: &Looks<'_>,
    path: &Path,
    settings: &Settings,
    doing: Hears<'_>,
) -> Result<Exported, Box<dyn Error>> {
    let ending = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_lowercase);
    let version = match ending.as_deref() {
        Some("obj" | "glb") => settings.version,
        _ => 0,
    };
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut told = format!("Exported {file} with {} quads", model.sizes()[version]);
    let mut files = vec![path.to_owned()];
    match ending.as_deref() {
        Some("obj") => {
            whole(path, |to| write_obj(&model.joined(), version, to))?;
            told += ". An .obj has only quads, without bones, moves or textures.";
            if let Some(behind) = left_behind(looks.scars) {
                told += &format!(" {behind}");
            }
        }
        Some(ending @ ("fbx" | "glb")) => {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let folder = format!("{stem}_textures");
            let there = path.with_file_name(&folder);
            fs::create_dir_all(&there)?;
            // Large ones take a while to pack. Not many may wait for that at once, because
            // they take a lot of memory.
            let (ready, next) = mpsc::sync_channel::<Texture>(0);
            let next = Mutex::new(next);
            doing("Painting the textures".into());
            let called = |texture: &Texture| match texture.file() {
                file if settings.for_unreal => unreal_file(&model.name, &file),
                file if settings.for_unity => file.replace("_orm.", "_surface."),
                file => file,
            };
            let pack = || -> io::Result<()> {
                loop {
                    let texture = next.lock().expect("nobody panics").recv();
                    let Ok(texture) = texture else {
                        return Ok(());
                    };
                    save(&texture, &there.join(called(&texture)), settings)?;
                }
            };
            thread::scope(|scope| {
                let packers = [(); PACKERS].map(|()| scope.spawn(pack));
                let mut hand = |texture: Texture| {
                    files.push(there.join(called(&texture)));
                    doing(format!("Painting the textures, {} done", files.len() - 1));
                    ready.send(texture)
                };
                let hair = match ending {
                    "glb" => looks.see_through(),
                    _ => looks.hair.to_vec(),
                };
                let handed = hair.into_iter().try_for_each(&mut hand);
                let scars = looks.scars.iter().flatten();
                let baked = handed.and_then(|()| {
                    bake(model, scars, looks.masks, looks.coats, settings.side, hand)
                });
                drop(ready);
                for packer in packers {
                    packer.join().expect("packing does not panic")?;
                }
                baked.map_err(io::Error::other)
            })?;
            doing(format!("Writing {file}"));
            let ground = floor.map(|floor| floor.height);
            whole(path, |to| {
                if ending == "glb" {
                    return write_glb(&model.for_engine(ground), version, Some(&folder), to);
                }
                if settings.for_unreal {
                    let model = model.for_unreal(ground);
                    let folder = (!settings.is_sent).then_some(&*folder);
                    return write_unreal_fbx(&model, folder, to);
                }
                if settings.for_unity {
                    return write_unity_fbx(&model.for_engine(ground), to);
                }
                write_fbx(&model.joined(), Some(&folder), to)
            })?;
            told += &format!(". Its textures are in {folder}.");
        }
        _ => return Err("a mesh is an .fbx, a .glb or an .obj file".into()),
    }
    for notice in &model.notices {
        told += &format!(" {notice}.");
    }
    Ok(Exported {
        told,
        files,
        moves: model
            .clips
            .iter()
            .map(|clip| Played {
                name: clip.name.clone(),
                loops: clip.loops,
            })
            .collect(),
        skeleton: Skeleton::of(model),
    })
}

/// Writes a file in one step. A build that is stopped halfway must not take half a mesh for
/// a finished one the next time.
fn whole(path: &Path, write: impl FnOnce(BufWriter<&File>) -> io::Result<()>) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    let part = path.with_file_name(name);
    let written = File::create(&part)
        .and_then(|file| write(BufWriter::new(&file)))
        .and_then(|()| fs::rename(&part, path));
    if written.is_err() {
        // The first error matters more than a leftover file.
        let _ = fs::remove_file(&part);
    }
    written
}

/// Unity's order: how much metal, how much light gets into folds, how much of the fine shape
/// shows, and how smooth it is. All of its ways to draw read this one. Ours has the second, how
/// rough it is, and the first.
fn for_unity(surface: &[u8]) -> Vec<u8> {
    let pixels = surface.as_chunks::<3>().0.iter();
    let turned = pixels.flat_map(|[light, rough, metal]| [*metal, *light, 255, 255 - rough]);
    turned.collect()
}

fn save(texture: &Texture, path: &Path, settings: &Settings) -> io::Result<()> {
    let to = BufWriter::new(File::create(path)?);
    let side = texture.side as u32;
    let mut png = png::Encoder::new(to, side, side);
    let is_surface = settings.for_unity && texture.shows == "orm";
    png.set_color(match texture.channels {
        _ if is_surface => png::ColorType::Rgba,
        1 => png::ColorType::Grayscale,
        4 => png::ColorType::Rgba,
        _ => png::ColorType::Rgb,
    });
    if texture.shows == "color" {
        png.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    }
    let mut png = png.write_header()?;
    if settings.for_unreal && texture.shows == "normal" {
        // In Unreal green points down.
        let mut pixels = texture.pixels.clone();
        for green in pixels.iter_mut().skip(1).step_by(3) {
            *green = 255 - *green;
        }
        png.write_image_data(&pixels)?;
    } else if is_surface {
        png.write_image_data(&for_unity(&texture.pixels))?;
    } else {
        png.write_image_data(&texture.pixels)?;
    }
    png.finish()?;
    Ok(())
}
