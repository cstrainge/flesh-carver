//! Beats up a finished creature with random edits, as an artist in a hurry would. Nothing
//! may crash or vanish, the file has to say what is on the screen, and undo has to bring
//! back exactly what was there.
//!
//! A new tool belongs in [`Edit`], so that it gets the same beating. To beat harder, set
//! `FLESH_BEATINGS` to how many creatures to go through. `FLESH_BEATING` runs only one.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use flesh_creature::Document;
use flesh_kernel::{Floor, Follow, PaintBlend, Tip, Vec3, Veins, twin_name};

use super::*;

const BEAST: &str = include_str!("../../tests/fixtures/beast.flesh");
const REACH: f32 = 0.013;
/// How many strokes it comes with.
const PREPARED: usize = 3;
/// How many edits each creature takes.
const EDITS: usize = 14;

/// Numbers that look random, and are the same every time.
pub(super) struct Dice(pub(super) u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Others, whose rolls leave these as they are.
    fn aside(&self) -> Self {
        Self(!self.0 << 5)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.roll() % count.max(1) as u64) as usize
    }

    pub(super) fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * (self.roll() % 10_001) as f32 / 10_000.0
    }

    pub(super) fn pick<T: Clone>(&mut self, of: &[T]) -> Option<T> {
        (!of.is_empty()).then(|| of[self.below(of.len())].clone())
    }
}

/// What some of the turns are for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Extra {
    Hair,
    Web,
    Strings,
    Bones,
    Vein,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edit {
    Stretch,
    Pose,
    Key,
    Thicken,
    Crease,
    Bend,
    Wring,
    Stop,
    Tie,
    SlideLimb,
    WholeLimb,
    /// Several parts at once, by their gizmo.
    Several,
    Harden,
    AddJoint,
    Dissolve,
    Split,
    CutOff,
    Grow,
    DrawLimb,
    Shape,
    Fat,
    Muscle,
    MovePlate,
    ReshapePlate,
    TunePlate,
    Punch,
    DeletePlate,
    PullMuscle,
    TuneMuscle,
    StringMuscle,
    LayMuscles,
    RerunMuscles,
    MoveEye,
    TuneEye,
    TuneMouth,
    CloseMouth,
    Express,
    TuneSkin,
    Fan,
    Row,
    Duplicate,
    Hide,
    Sculpt,
    MoveStroke,
    TuneStroke,
    DeleteStroke,
    Scar,
    GrowVeins,
    TuneVeins,
    MoveVein,
    DeleteVein,
    PullLock,
    BendLock,
    TuneLock,
    CutLock,
    Comb,
    PaintHair,
    StyleHair,
    /// A row of feathers is pulled out, or the picked one is changed.
    Feathers,
    PullWeb,
    MoveWeb,
    TuneWeb,
    Paint,
    Mask,
    /// Only one limb shows, or all of it again. The edits after it have to live with that.
    Isolate,
    PullString,
    TuneString,
    CutString,
    MakeSlider,
    MoveSlider,
    /// Edit layers are made, picked, hidden and merged. What is picked stays in hand for the
    /// edits after it.
    Layers,
    /// Down to the bones, one of the things to do there, and back up.
    Bones,
    Mirror,
    MoveFloor,
    /// The file was written and read again.
    Reread,
    Undo,
    Redo,
}

const ALL: [Edit; 53] = [
    Edit::Feathers,
    Edit::Layers,
    Edit::Stretch,
    Edit::Pose,
    Edit::Key,
    Edit::Thicken,
    Edit::Crease,
    Edit::Bend,
    Edit::Wring,
    Edit::Stop,
    Edit::Tie,
    Edit::SlideLimb,
    Edit::WholeLimb,
    Edit::Several,
    Edit::Harden,
    Edit::AddJoint,
    Edit::Dissolve,
    Edit::Split,
    Edit::CutOff,
    Edit::Grow,
    Edit::DrawLimb,
    Edit::Shape,
    Edit::Fat,
    Edit::Muscle,
    Edit::MovePlate,
    Edit::ReshapePlate,
    Edit::TunePlate,
    Edit::Punch,
    Edit::DeletePlate,
    Edit::PullMuscle,
    Edit::TuneMuscle,
    Edit::StringMuscle,
    Edit::LayMuscles,
    Edit::RerunMuscles,
    Edit::MoveEye,
    Edit::TuneEye,
    Edit::TuneMouth,
    Edit::CloseMouth,
    Edit::Express,
    Edit::TuneSkin,
    Edit::Fan,
    Edit::Row,
    Edit::Duplicate,
    Edit::Hide,
    Edit::Sculpt,
    Edit::MoveStroke,
    Edit::TuneStroke,
    Edit::DeleteStroke,
    Edit::Scar,
    Edit::Mirror,
    Edit::MoveFloor,
    Edit::Undo,
    Edit::Redo,
];

/// These come on top, now and then, so that every creature gets some.
const ON_MASKS: [Edit; 3] = [Edit::Paint, Edit::Paint, Edit::Mask];

const ON_VEINS: [Edit; 4] = [
    Edit::GrowVeins,
    Edit::TuneVeins,
    Edit::MoveVein,
    Edit::DeleteVein,
];
const ON_HAIR: [Edit; 9] = [
    Edit::StyleHair,
    Edit::PaintHair,
    Edit::PaintHair,
    Edit::Comb,
    Edit::PullLock,
    Edit::PullLock,
    Edit::BendLock,
    Edit::TuneLock,
    Edit::CutLock,
];
const ON_WEBS: [Edit; 5] = [
    Edit::PullWeb,
    Edit::PullWeb,
    Edit::PullWeb,
    Edit::MoveWeb,
    Edit::TuneWeb,
];
const ON_BONES: [Edit; 1] = [Edit::Bones];
const ON_SLIDERS: [Edit; 3] = [Edit::MakeSlider, Edit::MoveSlider, Edit::Layers];
const ON_STRINGS: [Edit; 5] = [
    Edit::Isolate,
    Edit::PullString,
    Edit::PullString,
    Edit::TuneString,
    Edit::CutString,
];
/// What a slider is made of.
const RESHAPING: [Edit; 14] = [
    Edit::Stretch,
    Edit::Stretch,
    Edit::Thicken,
    Edit::WholeLimb,
    Edit::Shape,
    Edit::Fat,
    Edit::Muscle,
    Edit::MovePlate,
    Edit::TuneMuscle,
    Edit::Sculpt,
    Edit::Sculpt,
    Edit::Scar,
    Edit::Paint,
    Edit::Undo,
];

impl Edit {
    /// Whether something is meant to go.
    fn removes(self) -> bool {
        matches!(
            self,
            Self::Dissolve
                // The skin between two fingers, if it goes between them.
                | Self::Split
                | Self::CutOff
                | Self::DeletePlate
                | Self::CloseMouth
                | Self::Undo
                | Self::Redo
        )
    }
}

fn open(name: &str) -> (Studio, PathBuf) {
    let folder = std::env::temp_dir().join(format!("beating-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("beast.flesh");
    std::fs::write(&path, BEAST).unwrap();
    let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
    studio.set_mirror(true);
    // Fine work to lose.
    let camera = facing(&studio, 0.3, 0.1);
    let places = [
        ["limb_left.1", "limb_left.2"],
        ["body.0", "body.1"],
        ["limb2_left.0", "limb2_left.1"],
    ];
    let places = places.map(|ends| {
        ends.map(|name| {
            let joint = studio.handle_named(name).unwrap();
            camera.locate(studio.handles()[joint].position)
        })
    });
    let [arm, belly, thigh] = places;
    sculpt(&mut studio, &camera, arm[0], arm[1]);
    sculpt(&mut studio, &camera, belly[0], belly[1]);
    scar(&mut studio, &camera, thigh[0], thigh[1]);
    assert_eq!(steps(&studio), PREPARED);
    (studio, path)
}

fn facing(studio: &Studio, yaw: f32, pitch: f32) -> OrbitCamera {
    let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
    (camera.yaw, camera.pitch) = (yaw, pitch);
    camera
}

fn on_way(from: [f32; 2], to: [f32; 2], steps: usize) -> impl Iterator<Item = [f32; 2]> {
    (1..=steps).map(move |i| {
        let t = i as f32 / steps as f32;
        [0, 1].map(|k| from[k] + (to[k] - from[k]) * t)
    })
}

fn sculpt(studio: &mut Studio, camera: &OrbitCamera, from: [f32; 2], to: [f32; 2]) {
    if studio.sculpt_press(camera, camera.ray(from[0], from[1]), false, false) {
        for at in on_way(from, to, 8) {
            studio.sculpt_drag(camera.eye(), camera.ray(at[0], at[1]));
        }
        studio.sculpt_release();
    }
}

fn scar(studio: &mut Studio, camera: &OrbitCamera, from: [f32; 2], to: [f32; 2]) {
    if studio.wound_press(camera, camera.ray(from[0], from[1]), false) {
        for at in on_way(from, to, 8) {
            studio.sculpt_drag(camera.eye(), camera.ray(at[0], at[1]));
        }
        studio.sculpt_release();
    }
}

/// The name of everything that the artist put there.
fn parts(studio: &Studio) -> BTreeSet<String> {
    let body = studio.armature();
    let handles = studio.handles().iter();
    let joints = handles.map(|handle| format!("joint {}", body.name(handle.joint)));
    let plates = body.plates().iter().map(|p| format!("plate {}", p.name));
    let straps = body.straps().iter().map(|s| format!("muscle {}", s.name));
    let eyes = body.eyes().iter().map(|e| format!("eye {}", e.name));
    let webs = body.webs().iter().map(|w| format!("web {}", w.name));
    let heads = body.heads().iter().map(|h| format!("head {}", h.name));
    let named = joints.chain(plates).chain(straps);
    named.chain(eyes).chain(webs).chain(heads).collect()
}

/// What was made on each edit layer, by the names in the file.
fn on_layers(studio: &Studio) -> BTreeMap<String, Vec<String>> {
    let document = studio.document.as_ref().unwrap();
    let layers = studio.edit_layers().into_iter();
    layers
        .map(|layer| {
            let parts = document.parts_on_layer(&layer.name);
            (layer.name, parts)
        })
        .collect()
}

/// Whether something from [`parts`] is one of these in the file, which has mirrored ones once.
fn is_one_of(part: &str, names: &[String]) -> bool {
    let name = part.split_once(' ').map_or(part, |(_, name)| name);
    // A joint is named after its limb.
    let name = name.split('.').next().unwrap();
    let sides = [
        Some(name),
        name.strip_suffix("_left"),
        name.strip_suffix("_right"),
    ];
    let mut sides = sides.into_iter().flatten();
    sides.any(|name| names.iter().any(|other| other == name))
}

/// Does one edit somewhere. Returns what it was done to.
fn beat(studio: &mut Studio, dice: &mut Dice, edit: Edit) -> String {
    let camera = facing(studio, dice.between(-3.1, 3.1), dice.between(-0.9, 0.9));
    let handle = dice.below(studio.handles().len());
    let name = studio.handle_name(handle).to_owned();
    let position = studio.handles()[handle].position;
    let at = camera.locate(position);
    let by = [0, 1].map(|_| dice.between(-0.6, 0.6));
    let to = [at[0] + by[0], at[1] + by[1]];
    // What an artist does with the key held.
    let leaps = by[0] > 3.0 * by[1].abs();
    let ray = |at: [f32; 2]| camera.ray(at[0], at[1]);
    // On the body, but anywhere.
    let place = [at[0] + 0.05 * by[0], at[1] + 0.05 * by[1]];
    // Nobody can take hold of one that is hidden, or that was sliced off.
    let plates: Vec<_> = studio
        .shown_armature()
        .plates()
        .iter()
        .filter(|p| studio.flesh().plate(&p.name).is_some())
        .map(|p| p.name.clone())
        .collect();
    let plate = dice.pick(&plates);
    let straps: Vec<_> = studio
        .armature
        .straps()
        .iter()
        .map(|s| s.name.clone())
        .collect();
    let strap = dice.pick(&straps);
    match edit {
        Edit::Stretch | Edit::Pose | Edit::Grow => {
            let tool = match edit {
                Edit::Stretch => Tool::Stretch,
                Edit::Pose => Tool::Pose,
                _ => Tool::Grow,
            };
            let follow = dice.pick(&[Follow::Limb, Follow::Nothing]).unwrap();
            studio.grab(handle, &camera, ray(at), tool);
            for at in on_way(at, to, 4) {
                studio.pull(camera.eye(), ray(at), follow);
            }
            studio.drop_joint();
        }
        Edit::DrawLimb => {
            studio.set_growth(Growth::Draw);
            studio.set_drawn(Drawn {
                strands: 1 + dice.below(3) as u32,
                coil: dice.pick(&[0.0, 0.0, 1.5]).unwrap(),
                tip: dice.between(0.1, 1.0),
            });
            studio.grab(handle, &camera, ray(at), Tool::Grow);
            let across = [to[1] - at[1], at[0] - to[0]].map(|by| by * dice.between(0.1, 0.4));
            for (i, p) in on_way(at, to, 8).enumerate() {
                let side = [0.0, 1.0, 0.0, -1.0][i % 4];
                studio.pull(
                    camera.eye(),
                    ray([0, 1].map(|k| p[k] + across[k] * side)),
                    Follow::Limb,
                );
            }
            studio.thicken(dice.between(0.5, 1.6));
            studio.drop_joint();
            studio.set_growth(Growth::Pull);
        }
        Edit::Key => {
            studio.stand("move1", dice.below(48) as u32);
            let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
            let from = studio.handles()[handle].position;
            let to = from + Vec3::new(dice.between(-0.2, 0.2), dice.between(-0.2, 0.2), 0.0);
            let ray = |p: Vec3| p - camera.eye();
            studio.grab(handle, &camera, ray(from), Tool::Pose);
            studio.pull(camera.eye(), ray(to), Follow::Limb);
            studio.drop_joint();
            studio.stand("move1", dice.below(48) as u32);
            studio.blink();
            studio.tend_take();
            studio.show_weight(dice.below(2) == 0);
            studio.tend_weight();
            studio.ghost(dice.between(0.0, 48.0));
            if dice.below(4) == 0 {
                studio.take_weight();
            }
            studio.perform("move1", dice.between(0.0, 48.0), 0.3);
            studio.stop_playing();
        }
        Edit::Thicken => {
            let thick = studio.thickness(handle);
            studio.set_thickness(handle, thick * dice.between(0.2, 3.0));
            studio.drop_joint();
        }
        Edit::Crease => {
            studio.set_crease(handle, dice.between(0.0, 1.0), dice.below(2) == 0);
            studio.drop_joint();
        }
        Edit::Bend => {
            let whole = dice.below(4);
            if whole == 0 && studio.is_curved(handle).is_some() {
                studio.set_curved(handle, dice.below(2) == 0);
            } else if whole == 1 {
                studio.straighten(handle, dice.below(2) == 0);
            } else if studio.bow_press(handle, &camera, place, 0.01) {
                for at in on_way(place, to, 4) {
                    studio.bow_drag(at);
                }
                studio.bow_release();
            }
        }
        Edit::Wring => {
            if studio.wring(handle).is_none() {
                return name;
            }
            studio.set_wring(handle, dice.between(0.0, 1.0));
            studio.drop_joint();
        }
        Edit::Stop => {
            if studio.stop(handle).is_some_and(|stop| stop.is_limit) {
                studio.go_further(handle);
            } else {
                studio.stop_here(handle);
            }
        }
        Edit::Tie => {
            let limbs: Vec<_> = studio.handles().iter().map(|h| h.joint).collect();
            let other = dice.pick(&limbs).unwrap();
            let names = [studio.handles()[handle].joint, other];
            let names = names.map(|joint| studio.armature.name(joint).into());
            let group = std::mem::replace(&mut studio.group, names.map(Part::Joint).to_vec());
            if let Some(is_tied) = studio.is_tied() {
                studio.tie(!is_tied);
            }
            studio.group = group;
        }
        Edit::SlideLimb => {
            let starts: Vec<_> = (0..studio.handles().len())
                .filter(|handle| studio.starts_limb(*handle))
                .collect();
            let Some(start) = dice.pick(&starts) else {
                return name;
            };
            let name = studio.handle_name(start).to_owned();
            let at = camera.locate(studio.handles()[start].position);
            if studio.limb_press(start, &camera, at) {
                for at in on_way(at, camera.locate(position), 4) {
                    studio.limb_drag(&camera, at);
                }
                studio.limb_release();
            }
            return format!("{name} to {position}");
        }
        Edit::Harden => {
            studio.set_solid_dial(handle, 0, dice.between(0.0, 1.0));
            studio.drop_joint();
            let index = dice.below(studio.solid_dials(handle).len());
            if let Some(dial) = studio.solid_dials(handle).get(index) {
                let [low, high] = dial.range;
                studio.set_solid_dial(handle, index, dice.between(low, high));
                studio.drop_joint();
            }
        }
        Edit::AddJoint => {
            studio.split(handle);
        }
        Edit::Dissolve => {
            studio.dissolve(handle);
        }
        Edit::WholeLimb => {
            let Some(first) = studio.whole_limb(handle) else {
                return name;
            };
            let name = studio.armature.name(first).to_owned();
            let grips = [
                Grip::Along,
                Grip::Around,
                Grip::Out,
                Grip::Turn,
                Grip::Aim,
                Grip::Size,
                // Only what is solid has these.
                Grip::Thick,
                Grip::Hook,
            ];
            let grip = dice.pick(&grips).unwrap();
            if dice.between(0.0, 1.0) < 0.3 {
                let index = grips.iter().position(|other| *other == grip).unwrap() % WHOLE;
                let value = studio.whole_limb_dials(first)[index].value;
                studio.set_whole_limb_dial(first, index, value * dice.between(0.4, 2.0));
                studio.limb_release();
                studio.drop_joint();
            } else if let Some(at) = studio
                .limb_gizmo(first, &camera)
                .and_then(|gizmo| gizmo.place(grip))
                && studio.limb_grip_press(first, &camera, at, 0.013)
            {
                let to = [0, 1].map(|i| at[i] + dice.between(-0.08, 0.08));
                for at in on_way(at, to, 4) {
                    studio.limb_drag(&camera, at);
                }
                studio.limb_release();
            }
            return name;
        }
        Edit::Several => {
            let mut parts = Vec::new();
            for _ in 0..2 + dice.below(3) {
                let handle = dice.below(studio.handles().len());
                let joint = Part::Joint(studio.handle_name(handle).into());
                let limb = studio.whole_limb(handle);
                let limb = limb.map(|limb| Part::Limb(studio.armature.name(limb).into()));
                let plates: Vec<_> = studio.armature.plates().iter().collect();
                let plate = dice
                    .pick(&plates)
                    .map(|plate| Part::Plate(plate.name.clone()));
                let straps: Vec<_> = studio.armature.straps().iter().collect();
                let strap = dice
                    .pick(&straps)
                    .map(|strap| Part::Strap(strap.name.clone()));
                let any = [Some(joint), limb, plate, strap].into_iter().flatten();
                parts.extend(dice.pick(&any.collect::<Vec<_>>()));
            }
            parts.dedup();
            let name = format!("{parts:?}");
            studio.group = parts;
            let grips = [
                Grip::Along,
                Grip::Around,
                Grip::Out,
                Grip::Turn,
                Grip::Aim,
                Grip::Size,
            ];
            let grip = dice.pick(&grips).unwrap();
            let gizmo = studio.group_gizmo(&camera);
            if let Some(at) = gizmo.and_then(|gizmo| gizmo.place(grip))
                && studio.group_grip_press(&camera, at, 0.013)
            {
                let to = [0, 1].map(|i| at[i] + dice.between(-0.08, 0.08));
                for at in on_way(at, to, 4) {
                    studio.group_drag(&camera, at, Follow::Limb);
                }
                studio.group_release();
            }
            studio.ungroup();
            return format!("{grip:?} {name}");
        }
        Edit::Split => {
            if studio.cleave(handle).is_ok() {
                studio.set_split_dial(0, dice.between(0.0, 1.0));
                studio.set_split_dial(1, dice.between(-90.0, 90.0));
                studio.finish_split_dial();
            }
        }
        Edit::CutOff => {
            studio.delete(handle);
        }
        Edit::Shape => {
            let is_spot = dice.between(0.0, 1.0) < 0.5;
            studio.shape_spot(is_spot);
            let chosen = (dice.between(0.0, 1.0) < 0.5).then_some(handle);
            if studio.press_shape(&camera, ray(place), chosen) {
                for at in on_way(place, to, 4) {
                    studio.pull_shape(camera.eye(), ray(at));
                }
                studio.release_shape();
            }
        }
        Edit::Fat => {
            studio.set_fat(dice.between(-1.0, 1.0));
            studio.set_jiggle(dice.between(0.0, 1.0));
            studio.set_squish(dice.between(0.0, 1.0));
            studio.set_tight(dice.between(-0.5, 1.0));
            studio.slap();
            for _ in 0..3 {
                studio.wobble(1.0 / 60.0);
                studio.press_flat();
            }
            studio.lay_flat();
            studio.drop_joint();
            if studio.sac_press(&camera, ray(place)) {
                studio.sac_drag(camera.eye(), ray(to));
                studio.sac_release();
            }
            if let Some(sac) = studio.picked_sac().cloned() {
                let full = dice.between(-0.3, 2.0).max(0.0);
                studio.set_sac(flesh_kernel::Sac { full, ..sac });
                studio.sac_release();
                if dice.between(0.0, 1.0) < 0.3 {
                    studio.delete_sac();
                }
            }
        }
        Edit::Muscle => {
            if studio.limb_muscle_dial(handle).is_some() {
                studio.set_limb_muscle(handle, dice.between(0.0, 3.0));
                studio.release_muscle();
            }
            if let Some(place) = studio.bulge_place(handle) {
                let from = camera.locate(place);
                if studio.bulge_press(handle, &camera, from) {
                    let by = [0; 2].map(|_| dice.between(-0.2, 0.2));
                    let to = [from[0] + by[0], from[1] + by[1]];
                    on_way(from, to, 4).for_each(|at| studio.bulge_drag(at));
                    studio.release_muscle();
                }
            }
        }
        Edit::MovePlate | Edit::ReshapePlate => {
            let Some(plate) = plate else { return name };
            studio.pick_plate(plate.clone());
            let origin = studio.flesh().plate(&plate).unwrap().origin;
            let mut from = camera.locate(origin);
            if edit == Edit::ReshapePlate {
                let dots = studio.corner_dots(&camera, REACH);
                let Some(dot) = dice.pick(&dots) else {
                    return plate.to_string();
                };
                from = dot.at;
            }
            if studio.select_press(&camera, from, REACH) {
                let to = [from[0] + 0.4 * by[0], from[1] + 0.4 * by[1]];
                for at in on_way(from, to, 4) {
                    studio.select_drag(&camera, at);
                }
                studio.select_release();
            }
            return plate.to_string();
        }
        Edit::TunePlate => {
            let Some(plate) = plate else { return name };
            studio.pick_plate(plate.clone());
            let dials = studio.dials();
            let index = dice.below(dials.len());
            let [low, high] = dials[index].range;
            studio.set_dial(index, dice.between(low, high));
            studio.finish_dial();
            return format!("{plate} {}", dials[index].label);
        }
        Edit::Punch => {
            let Some(plate) = plate else { return name };
            studio.pick_plate(plate.clone());
            let origin = studio.flesh().plate(&plate).unwrap().origin;
            studio.punch_hole(&camera, camera.locate(origin));
            return plate.to_string();
        }
        Edit::DeletePlate => {
            let Some(plate) = plate else { return name };
            studio.plate_delete(&plate);
            return plate.to_string();
        }
        Edit::Isolate => {
            if studio.isolated().is_some() {
                studio.show_all();
            } else {
                let limb = studio.whole_limb(handle);
                studio.isolate(&[limb.unwrap_or(studio.handles()[handle].joint)]);
            }
        }
        Edit::PullString => {
            let shown: Vec<_> = studio.flesh().plates().iter().map(|p| p.origin).collect();
            let ends = [dice.pick(&shown), dice.pick(&shown)].map(|p| p.unwrap_or(position));
            let [from, to] = ends.map(|p| camera.locate(p));
            if studio.string_pull(&camera, from, REACH) {
                for at in on_way(from, to, 4) {
                    studio.string_drag(&camera, at);
                }
                studio.string_release(&camera, to, REACH);
            }
        }
        Edit::TuneString => {
            let Some(plate) = plate else { return name };
            studio.pick_plate(plate.clone());
            let dials = studio.string_dials();
            if !dials.is_empty() {
                let index = dice.below(dials.len());
                let [low, high] = dials[index].range;
                studio.set_string_dial(index, dice.between(low, high));
                studio.finish_string_dial();
            }
            return plate.to_string();
        }
        Edit::CutString => {
            let ties: Vec<_> = studio.armature().ties().iter().collect();
            let tie = dice.pick(&ties).map(|tie| tie.name.to_string());
            let Some(tie) = tie else { return name };
            studio.string_delete(&tie);
            return tie;
        }
        Edit::PullMuscle => {
            let Some(strap) = strap else { return name };
            let line = studio.strap_line(&strap);
            let Some(on) = dice.pick(&line) else {
                return name;
            };
            // Its dots only work while it is selected.
            if dice.below(2) == 0 {
                studio.pick_muscle(&strap);
            }
            let knots = studio.muscle_knots(&camera, REACH);
            let knot = dice.pick(&knots).filter(|_| dice.below(2) == 0);
            let from = camera.locate(knot.map_or(on, |knot| knot.at));
            let hold = studio.muscle_hold(&camera, from, REACH, dice.below(4) == 0);
            let is_held = match hold {
                Some(MuscleHold::Knot(kind)) => studio.knot_press(kind, &camera, from, REACH),
                Some(MuscleHold::Grip(grip)) => studio.muscle_grip_press(&camera, from, grip),
                None => studio.muscles_press(&camera, from),
            };
            if is_held && matches!(hold, Some(MuscleHold::Knot(_))) {
                for at in on_way(from, to, 4) {
                    studio.strap_drag(&camera, at, leaps);
                }
                studio.strap_release();
            } else if is_held {
                for at in on_way(from, to, 4) {
                    studio.muscles_drag(&camera, at, leaps);
                }
                studio.muscles_release();
            }
            return strap.to_string();
        }
        Edit::TuneMuscle => {
            let dials = studio.strap_dials();
            if let Some(dial) = dice.pick(&dials) {
                let index = dials.iter().position(|other| *other == dial).unwrap();
                let [low, high] = dial.range;
                studio.set_strap_dial(index, dice.between(low, high));
                studio.finish_strap_dial();
            }
        }
        Edit::Hide => {
            studio.dress_press(camera.eye(), ray(place));
            studio.set_hide_zone(dice.pick(&HideZone::ALL).unwrap());
            studio.wear_look(dice.pick(&HideLook::ALL).unwrap());
            let dials = studio.hide_dials();
            let index = dice.below(dials.len());
            let [low, high] = dials[index].range;
            // Tiny pieces take long.
            let low = if index == 0 { 0.05 } else { low };
            studio.set_hide_dial(index, dice.between(low, high));
            studio.hide_release();
            let is_painted = dice.below(2) == 0;
            studio.paint_hide(is_painted);
            let mut wipes = false;
            while studio.hide_press(&camera, ray(at), wipes) {
                for at in on_way(at, to, 6) {
                    studio.sculpt_drag(camera.eye(), ray(at));
                }
                studio.sculpt_release();
                wipes = true;
                if dice.below(3) > 0 {
                    break;
                }
            }
            studio.show_masks(false);
            let label = &dials[index].label;
            return format!("{:?} {label}, painted {is_painted}", studio.dressed_limb());
        }
        Edit::StringMuscle => {
            if studio.strap_press(&camera, at, REACH, true) {
                for at in on_way(at, to, 4) {
                    studio.strap_drag(&camera, at, leaps);
                }
                studio.strap_release();
            }
        }
        Edit::LayMuscles => {
            studio.set_muscle_kind(dice.pick(&MuscleKind::ALL).unwrap());
            if studio.lay_press(&camera, at) {
                for at in on_way(at, to, 4) {
                    studio.muscles_drag(&camera, at, leaps);
                }
                studio.muscles_release();
            }
        }
        Edit::RerunMuscles => {
            let Some(strap) = strap else { return name };
            studio.pick_muscles(&strap);
            match dice.below(3) {
                0 => _ = studio.turn_muscles(),
                1 => _ = studio.flip_muscles(),
                _ => {
                    let ends = studio.muscle_ends(&camera);
                    if let Some((grip, from)) = dice.pick(&ends)
                        && studio.muscle_grip_press(&camera, from, grip)
                    {
                        for at in on_way(from, to, 4) {
                            studio.muscles_drag(&camera, at, leaps);
                        }
                        studio.muscles_release();
                    }
                }
            }
            return strap.to_string();
        }
        Edit::MoveEye | Edit::TuneEye => {
            let eyes: Vec<_> = studio.flesh().eyes().iter().map(|eye| eye.center).collect();
            let Some(eye) = dice.pick(&eyes) else {
                return name;
            };
            // Its rim gives another shape, or pulls the lid out from the side.
            let off = dice.pick(&[0.0, 0.0, 0.02, 0.05]).unwrap();
            let [x, y] = camera.locate(eye);
            let from = [x + off, y];
            if studio.eye_under(camera.eye(), ray(from)).is_none() {
                return "an eye that is out of sight".to_owned();
            }
            studio.eye_press(&camera, ray(from));
            if edit == Edit::MoveEye {
                for at in on_way(from, to, 4) {
                    studio.eye_drag(camera.eye(), ray(at));
                }
            }
            studio.eye_release();
            if edit == Edit::TuneEye {
                if dice.below(4) == 0 {
                    let has_ball = studio.tuned_eye().is_some_and(|eye| eye.has_ball);
                    studio.set_ball(!has_ball);
                    studio.set_socket(dice.below(2) == 0);
                }
                let dials = studio.eye_dials();
                let index = dice.below(dials.len());
                let [low, high] = dials[index].range;
                studio.set_eye_dial(index, dice.between(low, high));
                studio.eye_release();
            }
        }
        Edit::TuneMouth => {
            let dials = studio.mouth_dials();
            if !dials.is_empty() {
                let index = dice.below(dials.len());
                let [low, high] = dials[index].range;
                studio.set_mouth_dial(index, dice.between(low, high));
                studio.jaw_release();
                return dials[index].label.clone();
            }
        }
        Edit::CloseMouth => {
            studio.mouth_delete();
        }
        Edit::Express => {
            let old = dice.pick(&studio.expressions());
            match old {
                Some((name, _)) if dice.below(6) == 0 => {
                    studio.delete_expression(&name);
                    return name.to_string();
                }
                Some((name, _)) if dice.below(2) == 0 => studio.edit_expression(&name),
                _ => {
                    let name = ["snarl", "eyeBlink", "breath", "jawOpen"][dice.below(4)];
                    studio.new_expression(name);
                }
            }
            studio.set_pulls_skin(dice.below(2) == 0);
            studio.set_eyes_together(dice.below(2) == 0);
            if studio.tug_press(&camera, ray(place)) {
                for at in on_way(place, to, 3) {
                    studio.tug_drag(camera.eye(), ray(at));
                }
                studio.tug_wheel(dice.between(0.5, 2.0));
                studio.tug_release();
            } else if studio.face_press(&camera, ray(place)) {
                studio.face_drag(camera.eye(), ray(to));
                studio.face_release();
            }
            if dice.below(4) == 0 {
                studio.undo();
            }
            studio.finish_expression();
            for (name, _) in studio.expressions() {
                // Little enough to leave the rest where it is.
                studio.express(&name, 0.0);
            }
            studio.face_release();
        }
        Edit::TuneSkin => {
            let webs = studio.armature().webs().iter();
            let webs: Vec<_> = webs.map(|web| web.name.clone()).collect();
            studio.web_in_hand = dice.pick(&webs);
            let dials = studio.web_dials();
            if !dials.is_empty() {
                let index = dice.below(dials.len());
                let [low, high] = dials[index].range;
                studio.set_web_dial(index, dice.between(low, high));
                studio.web_release();
                return format!("{} {:?}", dials[index].label, studio.web_in_hand);
            }
        }
        Edit::Fan => {
            if studio.fan_press(&camera, place) || studio.fan_pull(&camera, place) {
                for at in on_way(place, to, 4) {
                    studio.fan_drag(&camera, at);
                }
                studio.fan_release();
            }
        }
        Edit::Row => {
            let Some(plate) = plate else { return name };
            studio.pick_plate(plate.clone());
            let origin = studio.flesh().plate(&plate).unwrap().origin;
            let from = camera.locate(origin);
            studio.pull_row(true);
            if studio.row_press(None, false, &camera, from) {
                let to = [from[0] + 0.4 * by[0], from[1] + 0.4 * by[1]];
                for at in on_way(from, to, 3) {
                    studio.row_drag(&camera, at);
                }
                studio.row_release();
            }
            studio.pull_row(false);
            return plate.to_string();
        }
        Edit::Duplicate => {
            let joints = studio.armature.joints(&studio.pose).into_iter();
            let limbs = joints.map(|(joint, _)| joint);
            let limbs = limbs.filter(|joint| studio.armature.name(*joint).ends_with(".0"));
            let limbs: Vec<_> = limbs.collect();
            let [from, onto] = [0; 2].map(|_| limbs[dice.below(limbs.len())]);
            // Right after another one, both would be one step.
            studio.duplicated = None;
            studio.set_finished(Some(from));
            studio.duplicate_more(&[onto]);
        }
        Edit::Sculpt => {
            let brush = dice.below(Brushes::ALL.len());
            let mut brushes = studio.brushes();
            brushes.picked = Brushes::ALL[brush];
            studio.set_brushes(brushes);
            let to = [at[0] + 0.2 * by[0], at[1] + 0.2 * by[1]];
            if brushes.picked == Brush::Trim {
                let ends = [at, to].map(|[x, y]| camera.ray(x, y));
                studio.trim(&camera, ends, dice.below(2) == 0);
            } else {
                sculpt(studio, &camera, at, to);
            }
        }
        Edit::Bones => {
            studio.set_depth(Anatomy::Bones);
            let what = dice.below(5);
            match what {
                0 | 1 => {
                    let brush = dice.below(Brushes::ALL.len());
                    let mut brushes = studio.brushes();
                    brushes.picked = Brushes::ALL[brush];
                    studio.set_brushes(brushes);
                    let to = [at[0] + 0.2 * by[0], at[1] + 0.2 * by[1]];
                    sculpt(studio, &camera, at, to);
                }
                2 if studio.bone_dials(handle).is_some() => {
                    let dial = match dice.below(2) {
                        0 => BoneDial::Thickness(dice.between(0.0, 1.0)),
                        _ => BoneDial::Width(dice.between(0.3, 3.0)),
                    };
                    studio.shape_bone(handle, dial);
                    studio.drop_joint();
                }
                _ if studio.bone_dials(handle).is_some() => {
                    let count = 1 + dice.below(8);
                    studio.shape_bone(handle, BoneDial::Segments(count));
                    studio.drop_joint();
                    let joint = studio.handles()[handle].joint;
                    let limb = studio.armature.name(joint).split('.').next().unwrap();
                    let segment = format!("{limb}/{}", dice.below(count));
                    if let [from, to] = studio.segment_line(&segment)[..] {
                        let at = camera.locate(from.lerp(to, 0.7));
                        if studio.segment_press(&camera, ray(at), at) {
                            let to = [at[0] + by[0], at[1] + by[1]];
                            for at in on_way(at, to, 4) {
                                studio.segment_drag(at);
                            }
                            studio.segment_release();
                        }
                    }
                }
                _ => {}
            }
            studio.set_depth(Anatomy::Clothes);
            return format!("{name}, thing {what}");
        }
        Edit::MoveStroke | Edit::TuneStroke | Edit::DeleteStroke => {
            let ray = camera.ray(at[0], at[1]);
            if studio.pick_stroke(&camera, ray)
                && let Some((brush, width, strength)) = studio.stroke_look()
            {
                match edit {
                    Edit::MoveStroke => {
                        studio.stroke_press(&camera, ray);
                        for i in 1..=4 {
                            let [x, y] = [0, 1].map(|k| at[k] + 0.05 * by[k] * i as f32);
                            studio.stroke_drag(&camera, camera.ray(x, y));
                        }
                    }
                    Edit::TuneStroke => {
                        let width = width * dice.between(0.5, 2.0);
                        studio.stroke_tune(brush, width, strength * dice.between(-1.0, 1.0));
                    }
                    _ => {
                        studio.stroke_delete();
                    }
                }
            }
            studio.drop_stroke();
        }
        Edit::Scar => {
            let to = [at[0] + 0.2 * by[0], at[1] + 0.2 * by[1]];
            scar(studio, &camera, at, to);
        }
        Edit::GrowVeins => {
            studio.vein_everywhere();
            if dice.below(2) == 0 {
                studio.vein_limb_press(camera.eye(), camera.ray(at[0], at[1]));
            }
            let has_grown = studio.grow_other_veins();
            return format!("{} {has_grown}", studio.vein_limb().unwrap_or("all"));
        }
        Edit::TuneVeins => {
            let look = studio.vein_look();
            let look = match dice.below(4) {
                0 => Veins {
                    count: 20 + dice.below(200),
                    ..look
                },
                1 => Veins {
                    width: dice.between(0.002, 0.012),
                    ..look
                },
                2 => Veins {
                    height: dice.between(-1.0, 1.0),
                    ..look
                },
                _ => {
                    studio.clear_veins();
                    look
                }
            };
            studio.tune_veins(look);
            studio.veins_release();
        }
        Edit::MoveVein | Edit::DeleteVein => {
            studio.show_veins(true);
            let ray = camera.ray(at[0], at[1]);
            if studio.pick_stroke(&camera, ray) {
                if edit == Edit::MoveVein {
                    studio.stroke_press(&camera, ray);
                    for i in 1..=4 {
                        let [x, y] = [0, 1].map(|k| at[k] + 0.03 * by[k] * i as f32);
                        studio.stroke_drag(&camera, camera.ray(x, y));
                    }
                } else {
                    studio.stroke_delete();
                }
            }
            studio.drop_stroke();
            studio.show_veins(false);
        }
        Edit::PullLock => {
            studio.set_lock_dial(0, dice.between(0.0, 1.0));
            studio.set_lock_dial(1, dice.between(0.0, 1.0));
            studio.lock_release();
            studio.drop_lock();
            if studio.lock_press(&camera, place, REACH) {
                for at in on_way(place, to, 8) {
                    studio.lock_drag(&camera, at);
                }
                studio.lock_release();
            }
        }
        Edit::PaintHair => {
            studio.set_hair_way(HairWay::Paint);
            for dial in 0..5 {
                // Little enough of it to be fast.
                let most = if dial == 2 { 0.5 } else { 1.0 };
                studio.set_lock_dial(dial, dice.between(0.0, most));
            }
            if studio.hair_press(&camera, place, dice.below(4) == 0) {
                for at in on_way(place, to, 3) {
                    studio.lock_drag(&camera, at);
                }
                studio.lock_release();
            }
            studio.set_hair_way(HairWay::Pull);
        }
        Edit::StyleHair => {
            studio.set_hair_way(HairWay::Style);
            for dial in 0..6 {
                studio.set_lock_dial(dial, dice.between(0.0, 1.0));
            }
            let mut color = || Vec3::from([0; 3].map(|_| dice.between(0.0, 1.0)));
            studio.set_hair_colors([color(), color()]);
            if studio.style_press(&camera, place) {
                studio.lock_drag(&camera, to);
                studio.lock_release();
            }
            studio.set_hair_way(HairWay::Pull);
        }
        Edit::Feathers => {
            studio.set_hair_way(HairWay::Feathers);
            for dial in 0..2 {
                studio.set_lock_dial(dial, dice.between(0.0, 1.0));
            }
            if studio.lock_press(&camera, place, REACH) {
                for at in on_way(place, to, 3) {
                    studio.lock_drag(&camera, at);
                }
                studio.lock_release();
            }
            if studio.has_lock() && dice.below(2) == 0 {
                if let Some(dot) = dice.pick(&studio.lock_dots()) {
                    let from = camera.locate(dot);
                    if studio.lock_press(&camera, from, REACH) {
                        studio.lock_drag(&camera, to);
                        studio.lock_release();
                    }
                }
                let dial = dice.below(4);
                studio.set_lock_dial(dial, dice.between(0.05, 1.0));
                studio.lock_release();
            }
            studio.set_hair_way(HairWay::Pull);
        }
        Edit::Comb => {
            studio.set_hair_way(HairWay::Comb);
            studio.set_lock_dial(0, dice.between(0.0, 1.0));
            studio.set_hair_way(HairWay::Pull);
            if studio.comb_press(&camera, place) {
                for at in on_way(place, to, 6) {
                    studio.lock_drag(&camera, at);
                }
                studio.lock_release();
            }
        }
        Edit::BendLock | Edit::TuneLock | Edit::CutLock => {
            let locks = studio.locks_of_hair();
            let middles: Vec<Vec3> = locks.iter().map(|lock| lock.points()[8].0).collect();
            let Some(middle) = dice.pick(&middles) else {
                return "no hair".to_owned();
            };
            let from = camera.locate(middle);
            // It can be behind the body.
            let Some((lock, along)) = studio.lock_near(&camera, from, REACH) else {
                return name;
            };
            studio.pick_lock(&camera, from, REACH);
            match edit {
                Edit::BendLock => {
                    let dots = studio.lock_dots();
                    let from = camera.locate(dice.pick(&dots).unwrap());
                    studio.lock_press(&camera, from, REACH);
                    let to = [from[0] + 0.3 * by[0], from[1] + 0.3 * by[1]];
                    for at in on_way(from, to, 4) {
                        studio.lock_drag(&camera, at);
                    }
                    studio.lock_release();
                }
                Edit::TuneLock => {
                    let dial = dice.below(8);
                    studio.set_lock_dial(dial, dice.between(0.0, 1.0));
                    studio.lock_release();
                }
                _ => studio.lock_cut(lock, along * dice.between(0.0, 1.0)),
            }
            studio.drop_lock();
            return format!("lock {lock:?}");
        }
        Edit::PullWeb => {
            // From here to another joint, which draws lines down a limb and from one to another.
            let other = dice.below(studio.handles().len());
            let end = camera.locate(studio.handles()[other].position);
            if !studio.line_press(&camera, place) {
                return name;
            }
            for at in on_way(place, end, 12) {
                studio.web_line_drag(&camera, at);
            }
            if studio.web_line_release() == Webbed::Line {
                let line = studio.web_line();
                let from = camera.locate(line[line.len() / 2]);
                if studio.line_grab(&camera, from, REACH) {
                    let to = [from[0] + 0.5 * by[0], from[1] + 0.5 * by[1]];
                    for at in on_way(from, to, 4) {
                        studio.web_line_drag(&camera, at);
                    }
                    studio.web_wheel(dice.between(0.5, 3.0));
                    studio.web_line_release();
                }
            }
            studio.drop_line();
        }
        Edit::MoveWeb | Edit::TuneWeb => {
            let marks: Vec<Vec3> = studio
                .flesh()
                .webs()
                .iter()
                .map(|w| w.panel.point(0.5, 0.5))
                .collect();
            let Some(middle) = dice.pick(&marks) else {
                return "no web".to_owned();
            };
            let from = camera.locate(middle);
            if !studio.pick_web(camera.eye(), ray(from)) {
                return "a hidden web".to_owned();
            }
            if edit == Edit::TuneWeb {
                let dials = studio.web_dials().len();
                studio.set_web_dial(dice.below(dials), dice.between(0.0, 1.0));
                studio.web_release();
            } else if studio.web_press(&camera, ray(from)) {
                let to = [from[0] + 0.3 * by[0], from[1] + 0.3 * by[1]];
                for at in on_way(from, to, 4) {
                    studio.web_drag(camera.eye(), ray(at));
                }
                studio.web_release();
            }
        }
        Edit::Paint => {
            let brush = studio.mask_brush();
            studio.set_mask_brush(MaskBrush {
                width: dice.between(0.006, 0.2),
                tip: Tip::presets()[dice.aside().below(14)].2,
                ..brush
            });
            let to = [at[0] + 0.2 * by[0], at[1] + 0.2 * by[1]];
            let wipes = dice.below(3) == 0;
            if studio.mask_press(&camera, ray(at), wipes) {
                for at in on_way(at, to, 8) {
                    studio.sculpt_drag(camera.eye(), ray(at));
                }
                studio.sculpt_release();
            }
        }
        Edit::Mask => {
            let mask = dice.below(studio.masks().len());
            studio.show_masks(dice.below(2) == 0);
            match dice.below(13) {
                _ if studio.masks().is_empty() => studio.add_mask(),
                0 => studio.add_mask(),
                1 => studio.remove_mask(mask),
                2 => studio.clear_mask(mask),
                3 => studio.export_mask(mask, dice.below(2) == 0),
                4 => {
                    studio.rename_mask(mask, ["mist", "Glow", "a b"][dice.below(3)]);
                }
                5 => {
                    let own = &mut dice.aside();
                    for _ in 0..dice.below(3) {
                        let shine = dice.below(101) as u8;
                        let look = flesh_kernel::Finish {
                            shine,
                            places: flesh_kernel::Places {
                                folds: shine / 2,
                                seams: shine,
                                around: shine / 3,
                                ..flesh_kernel::Places::default()
                            },
                            spread: flesh_kernel::Spread {
                                size: dice.below(101) as u8,
                                seed: shine,
                                ..flesh_kernel::Spread::default()
                            },
                            wears: dice.below(101) as u8,
                            raised: own.below(201) as i8,
                            keeps_color: own.below(3) == 0,
                            keeps_shine: own.below(3) == 0,
                            ..flesh_kernel::Finish::SCAR
                        };
                        studio.set_mask_finish((shine > 20).then_some(look));
                    }
                    studio.set_mask_strength(mask, dice.between(0.0, 1.0));
                    let (blend, ..) = PaintBlend::ALL[own.below(PaintBlend::ALL.len())];
                    studio.set_mask_blend(mask, blend);
                    studio.cling_mask(mask, own.below(3) == 0);
                    studio.finish_release();
                }
                6 => studio.move_mask(mask, dice.below(2) == 0),
                10 => {
                    let (name, _, kind) = crate::studio::READY_FAT[dice.below(5)];
                    studio.add_fat(name, kind);
                }
                11 => {
                    let mut kind = crate::studio::READY_FAT[dice.below(5)].2;
                    kind.thick = dice.between(0.0, 1.0);
                    studio.set_fat_kind(kind);
                    studio.finish_release();
                }
                8 => {
                    studio.add_inside();
                    let thick = flesh_kernel::Within::Depth(dice.between(0.0, 0.1));
                    let bones = flesh_kernel::Within::Bones;
                    studio.set_inside(mask, [thick, bones][dice.below(2)]);
                    studio.finish_release();
                }
                9 => {
                    let mut brushes = studio.brushes();
                    brushes.cuts = !brushes.cuts;
                    brushes.breaks_bones = dice.below(3) == 0;
                    brushes.gash.ragged = dice.below(101) as u8;
                    brushes.gash.burnt = 50 * dice.below(3) as u8;
                    studio.set_brushes(brushes);
                }
                7 => match dice.below(4) {
                    0 => studio.lock_mask(mask, true),
                    1 => studio.lock_mask(mask, false),
                    way => studio.hide_mask(mask, way == 2),
                },
                _ => studio.pick_mask(mask),
            }
        }
        Edit::MoveFloor => {
            let tilt = [dice.between(-0.5, 0.5), dice.between(-0.5, 0.5)];
            let height = dice.between(-1.0, 1.0);
            studio.set_floor(Floor { height, tilt });
            studio.release_floor();
            if dice.below(3) == 0 {
                studio.floor_to_feet();
            }
        }
        Edit::MakeSlider => {
            let sliders = studio.sliders();
            let old = dice.pick(&sliders).filter(|_| dice.below(3) == 0);
            let old = old.as_ref().map(|slider| &*slider.name);
            assert!(studio.start_slider(old));
            let mut done = Vec::new();
            for _ in 0..1 + dice.below(3) {
                let edit = dice.pick(&RESHAPING).unwrap();
                done.push(format!("{edit:?} {}", beat(studio, dice, edit)));
            }
            let result = studio.finish_slider("Beaten", "");
            if result.is_err() {
                studio.cancel_slider();
            }
            return format!("{old:?} of {} {result:?}", done.join(" and "));
        }
        Edit::Layers => {
            let layers = studio.edit_layers();
            let what = dice.below(9);
            let Some(layer) = dice.pick(&layers).filter(|_| dice.below(4) > 0) else {
                assert!(studio.add_layer());
                return "new".to_owned();
            };
            let name = &layer.name;
            let mut state = layer.layer.unwrap();
            match what {
                0 => assert!(studio.pick_layer(None)),
                1 | 2 => assert!(studio.pick_layer(Some(name))),
                3 | 4 => {
                    state.is_hidden = !state.is_hidden;
                    assert!(studio.set_layer(name, state));
                }
                5 => {
                    studio.set_slider(name, dice.between(0.0, 1.0));
                    studio.drop_joint();
                }
                6 => assert!(studio.copy_layer(name)),
                7 => return format!("merge {name} {:?}", studio.merge_layer(name)),
                _ => {
                    let sliders = studio.sliders();
                    let own = dice.pick(&sliders).filter(|slider| slider.is_own);
                    let Some(slider) = own else {
                        return "no slider".to_owned();
                    };
                    assert!(studio.turn_layer(&slider.name, slider.layer.is_none()));
                    return format!("turn {}", slider.name);
                }
            }
            return format!("{what} {name} of {}", layers.len());
        }
        Edit::MoveSlider => {
            let sliders = studio.sliders();
            match dice.below(6) {
                0 => studio.reset_sliders(),
                1 if !sliders.is_empty() => {
                    let slider = dice.pick(&sliders).unwrap();
                    assert!(studio.delete_slider(&slider.name));
                }
                _ => {
                    if let Some(slider) = dice.pick(&sliders) {
                        for _ in 0..3 {
                            studio.set_slider(&slider.name, dice.between(-1.0, 1.0));
                        }
                        studio.drop_joint();
                        return slider.name;
                    }
                }
            }
        }
        Edit::Mirror => studio.set_mirror(!studio.is_mirrored()),
        Edit::Reread => {
            let path = studio.document.as_ref().unwrap().path().to_owned();
            std::fs::write(&path, studio.contents().unwrap().join("\n")).unwrap();
            assert!(studio.reread(Document::open(&path).unwrap()));
        }
        Edit::Undo => {
            for _ in 0..(1 + dice.below(4)).min(steps(studio) - PREPARED) {
                studio.undo();
            }
        }
        Edit::Redo => studio.redo(),
    }
    name
}

fn steps(studio: &Studio) -> usize {
    studio.undo.steps()
}

/// Where everything is, and how far the plates and the ends of muscles are off the skin.
struct Places {
    joints: BTreeMap<String, Vec3>,
    plates: BTreeMap<String, Vec3>,
    /// Which way each plate faces.
    outs: BTreeMap<String, Vec3>,
    gaps: BTreeMap<String, f32>,
    /// Half of how thick each plate is.
    thick: BTreeMap<String, f32>,
}

impl Places {
    fn of(studio: &Studio) -> Self {
        let names = |i: usize| studio.handle_name(i).to_owned();
        let handles = studio.handles().iter().enumerate();
        let plates = studio.flesh().plates().iter();
        let plates: BTreeMap<_, _> = plates.map(|p| (p.name.to_string(), p.origin)).collect();
        let outs = studio.flesh().plates().iter();
        let outs = outs.map(|p| (p.name.to_string(), p.turn * Vec3::Z));
        let thick = studio.flesh().plates().iter();
        let thick = thick.map(|p| (p.name.to_string(), p.thickness)).collect();
        let mut body = studio.armature.clone();
        let straps: Vec<_> = body.straps().iter().map(|s| s.name.clone()).collect();
        for strap in &straps {
            body.remove_strap(strap);
        }
        let skin = body.compile_posed(&studio.pose).unwrap().bare();
        let gap = |p: Vec3| skin.distance(p).value;
        // Plates lie on top of muscles, and under clay.
        let whole = studio.armature.compile_posed(&studio.pose);
        let whole = whole.unwrap().bare();
        let gaps = plates
            .iter()
            .map(|(n, p)| (n.clone(), whole.distance(*p).value));
        let mut gaps: BTreeMap<_, _> = gaps.collect();
        for strap in &straps {
            let line = studio.strap_line(strap);
            for (end, at) in [("start", line.first()), ("end", line.last())] {
                gaps.extend(at.map(|at| (format!("{strap} {end}"), gap(*at))));
            }
        }
        Self {
            joints: handles
                .map(|(i, handle)| (names(i), handle.position))
                .collect(),
            plates,
            outs: outs.collect(),
            gaps,
            thick,
        }
    }

    /// What moved that has nothing to do with the edit, or came off the skin.
    fn compare(&self, now: &Self, edit: Edit, on: &str, near: &BTreeSet<String>) -> Vec<String> {
        let mut wrong = Vec::new();
        let moved = |was: &BTreeMap<String, Vec3>, now: &BTreeMap<String, Vec3>| -> Vec<String> {
            let both = was
                .iter()
                .filter_map(|(name, was)| Some((name, was, now.get(name)?)));
            // With an edit layer the file is read again, and has rounded what is on it.
            let far = both.filter(|(_, was, now)| was.distance(**now) > 2e-3);
            far.map(|(name, was, now)| format!("{name} moved by {}", *now - *was))
                .collect()
        };
        if !matches!(
            edit,
            Edit::Pose
                | Edit::SlideLimb
                | Edit::WholeLimb
                | Edit::Fan
                | Edit::Shape
                | Edit::MakeSlider
                | Edit::MoveSlider
                | Edit::Layers
        ) {
            let joints = moved(&self.joints, &now.joints).into_iter();
            wrong.extend(joints.filter(|joint| {
                let name = joint.split(' ').next().unwrap();
                !near.contains(name)
            }));
        }
        let rides = matches!(
            edit,
            Edit::MoveEye
                | Edit::TuneEye
                | Edit::TuneMouth
                | Edit::CloseMouth
                | Edit::TuneSkin
                | Edit::Sculpt
                | Edit::Bones
                | Edit::Scar
                | Edit::GrowVeins
                | Edit::TuneVeins
                | Edit::MoveVein
                | Edit::DeleteVein
                | Edit::PullLock
                | Edit::BendLock
                | Edit::TuneLock
                | Edit::CutLock
                | Edit::Comb
                | Edit::PaintHair
                | Edit::StyleHair
                | Edit::Feathers
                | Edit::PullWeb
                | Edit::MoveWeb
                | Edit::TuneWeb
                | Edit::Paint
                | Edit::Mask
                | Edit::MovePlate
                | Edit::ReshapePlate
                | Edit::TunePlate
                | Edit::Punch
                | Edit::DeletePlate
                | Edit::Row
        );
        // A muscle lifts the plates that it grows under, but never moves them sideways.
        if matches!(
            edit,
            Edit::PullMuscle
                | Edit::TuneMuscle
                | Edit::StringMuscle
                | Edit::LayMuscles
                | Edit::RerunMuscles
        ) {
            for (name, was) in &self.plates {
                let Some(way) = now.plates.get(name).map(|now| *now - *was) else {
                    continue;
                };
                // One that comes down off a thick muscle can end up facing another way.
                let aside = [self.outs[name], now.outs[name]]
                    .map(|out| way.reject_from_normalized(out).length());
                let aside = aside[0].min(aside[1]);
                if aside > 2e-3 + 0.5 * way.length() {
                    wrong.push(format!("{name} went aside by {way}"));
                }
            }
        }
        if rides {
            let own = on.split(' ').next().unwrap();
            let twin = twin_name(own);
            wrong.extend(
                moved(&self.plates, &now.plates)
                    .into_iter()
                    .filter(|plate| {
                        let name = plate.split(' ').next().unwrap();
                        name != own && Some(name) != twin.as_deref()
                    }),
            );
        }
        // What a slider pushes into the skin at one end comes out of it at the other.
        if !matches!(
            edit,
            Edit::TunePlate | Edit::Pose | Edit::MoveSlider | Edit::Layers
        ) {
            // The first of a row tilts up to lie over the next one.
            let tilted = [Some(on.to_owned()), twin_name(on)];
            let tilt = |name: &String| match edit {
                Edit::Row if tilted.contains(&Some(name.clone())) => 2.0 * self.thick[name],
                // A plate is stiff. With a corner pulled far away, its middle leaves a round body.
                Edit::MovePlate | Edit::ReshapePlate if tilted.contains(&Some(name.clone())) => 0.1,
                Edit::MakeSlider if on.contains(&format!("MovePlate {name} ")) => 0.1,
                _ => 0.0,
            };
            for (name, was) in &self.gaps {
                let most = was.max(0.0) + 0.03 + tilt(name);
                if let Some(now) = now.gaps.get(name).filter(|now| **now > most) {
                    wrong.push(format!("{name} was {was} off the skin, and is {now} now"));
                }
            }
        }
        wrong
    }
}

/// The joints that a change to one may take along: those beyond it, on both sides.
fn beyond(studio: &Studio, joint: &str) -> BTreeSet<String> {
    let twin = twin_name(joint);
    let from = [Some(joint), twin.as_deref()].into_iter().flatten();
    let from: Vec<_> = from.filter_map(|name| studio.armature.find(name)).collect();
    let handles = studio.handles().iter();
    let near = handles.filter(|h| from.iter().any(|from| studio.leads_to(*from, h.joint)));
    near.map(|h| studio.armature.name(h.joint).to_owned())
        .collect()
}

/// The joints that a tie may move to bring its ends together: those that lead to only one of
/// them, and what is beyond those.
fn between_ties(studio: &Studio) -> BTreeSet<String> {
    let body = &studio.armature;
    let ends = body.bonds().iter();
    let ends = ends.filter_map(|[a, b]| Some([body.end_of_limb(a)?, body.end_of_limb(b)?]));
    let ends: Vec<_> = ends.collect();
    let joints = || studio.handles().iter().map(|h| h.joint);
    let leads = |from, to| studio.leads_to(from, to);
    let bends = joints().filter(|at| ends.iter().any(|[a, b]| leads(*at, *a) != leads(*at, *b)));
    let bends: Vec<_> = bends.collect();
    let moves = joints().filter(|to| bends.iter().any(|at| leads(*at, *to)));
    moves.map(|joint| body.name(joint).to_owned()).collect()
}

/// What has to be true of any creature.
fn check(studio: &Studio, path: &Path, with_clay: bool) -> Result<(), String> {
    let is_finite = |p: Vec3| p.is_finite() && p.length() < 100.0;
    for (i, handle) in studio.handles().iter().enumerate() {
        if !is_finite(handle.position) {
            return Err(format!(
                "{} is at {}",
                studio.handle_name(i),
                handle.position
            ));
        }
    }
    for plate in studio.flesh().plates() {
        if !is_finite(plate.origin) {
            return Err(format!("{} is at {}", plate.name, plate.origin));
        }
    }
    let (middle, size) = studio.flesh().bounding_sphere();
    if !is_finite(middle) || !(0.01..100.0).contains(&size) {
        return Err(format!("it is {size} big"));
    }
    if !studio.undo.is_dirty() && studio.contents().as_ref() != studio.clean_texts() {
        return Err("it counts as saved, but the file would be another one".to_owned());
    }
    // The file says the same.
    // Reading all of the clay again takes a while, so that is only done in the end.
    let mut carving = studio.carving();
    if !with_clay {
        for stroke in &mut carving.strokes {
            stroke.retain(|scar| scar.hair().is_some() || scar.row().is_some());
        }
    }
    let [flesh, carving] = studio.document.as_ref().unwrap().contents(&carving);
    std::fs::write(path, format!("{flesh}\n{carving}")).unwrap();
    let document = Document::open(path).map_err(|error| format!("cannot be opened: {error}"))?;
    let again = Studio::open(document).ok_or("the file has no body")?;
    if parts(&again) != parts(studio) {
        let differs: Vec<_> = parts(&again)
            .symmetric_difference(&parts(studio))
            .cloned()
            .collect();
        return Err(format!("the file differs in {differs:?}"));
    }
    for (a, b) in again.handles().iter().zip(studio.handles()) {
        let apart = a.position.distance(b.position);
        if apart > 2e-3 {
            return Err(format!("a joint is {apart} away in the file"));
        }
    }
    let [there, here] = [&again, studio].map(Studio::locks_of_hair);
    if there.len() != here.len() {
        return Err(format!(
            "{} locks of hair, and {} in the file",
            here.len(),
            there.len()
        ));
    }
    let feathers = |studio: &Studio| -> Vec<_> {
        let rows = studio.strokes.iter().flatten();
        rows.map(|row| row.plumes(&studio.flesh))
            .filter(|row| !row.is_empty())
            .collect()
    };
    let [there, here_too] = [&again, studio].map(feathers);
    if there.len() != here_too.len() {
        return Err(format!(
            "{} rows of feathers, and {} in the file",
            here_too.len(),
            there.len()
        ));
    }
    for (a, b) in there.iter().flatten().zip(here_too.iter().flatten()) {
        let turned = a.quill.way.distance(b.quill.way);
        if !is_finite(b.root) || !is_finite(b.quill.way) || turned > 1e-2 {
            return Err(format!("a feather is {turned} away in the file"));
        }
    }
    let [there, here] = [&again, studio].map(Studio::locks_of_hair);
    let locks = studio.strokes.iter().flatten();
    let locks = locks.filter(|scar| scar.hair().is_some());
    let is_lost = locks.map(|lock| {
        // One of a limb that was cut off has no places left.
        let root = lock.places(&studio.flesh).first().copied().flatten();
        let depth = root.map(|root| studio.flesh.distance(root).value);
        depth.is_none_or(|depth| !(-0.02..0.1).contains(&depth))
    });
    let hairs = studio.strokes.iter().flatten();
    for hair in hairs.filter(|scar| with_clay && scar.hair().is_some()) {
        // However far the skin has gone since, it grows out of that.
        let places = hair.places(&studio.flesh);
        let is_over = |p: &Vec3| studio.flesh.distance(*p).value > -0.02;
        if places
            .first()
            .copied()
            .flatten()
            .is_some_and(|p| is_over(&p))
        {
            let root = hair.run(&studio.flesh)[0];
            let off = studio.flesh.distance(root).value;
            if off.abs() > 4e-3 {
                return Err(format!("hair starts {off} off the skin"));
            }
        }
    }
    // Where they come out of the skin. The end inside of it can point any way in a crease.
    let roots = |studio: &Studio| -> Vec<Option<Vec3>> {
        let locks = studio.strokes.iter().flatten();
        let locks = locks.filter(|scar| scar.hair().is_some() && scar.dose() > 0.0);
        let runs = locks.map(|lock| lock.run(&studio.flesh));
        let runs = runs.filter(|run| run.len() > 1);
        runs.map(|run| run.first().copied()).collect()
    };
    let roots: Vec<_> = roots(&again).into_iter().zip(roots(studio)).collect();
    for (i, ((a, b), is_lost)) in there.iter().zip(here).zip(is_lost).enumerate() {
        let far = b.points().iter().find(|(p, _)| !is_finite(*p));
        if let Some((p, _)) = far {
            return Err(format!("hair is at {p}"));
        }
        // Without its clay the skin is somewhere else. A root that a limb has swallowed can come
        // out on any side, and one that hangs far over rough skin can land beside where it did.
        let root = roots
            .get(i)
            .and_then(|(a, b)| Some(a.as_ref()?.distance((*b)?)));
        let ends = [
            root.unwrap_or(0.0),
            a.points()[15].0.distance(b.points()[15].0),
        ];
        // Clay that was read again can be a little off, and the hair on it goes along.
        let skin = roots.get(i).and_then(|(_, b)| *b).map_or(0.0, |root| {
            let [there, here] = [&again, studio].map(|s| s.flesh.distance(root).value);
            (there - here).abs()
        });
        if with_clay && !is_lost && ends[0].max(ends[1]) > 1e-2 + 2.0 * skin {
            return Err(format!("a lock is {ends:?} away in the file"));
        }
    }
    for (a, b) in again.flesh().plates().iter().zip(studio.flesh().plates()) {
        let apart = a.origin.distance(b.origin);
        if apart > 5e-3 {
            return Err(format!("{} is {apart} away in the file", a.name));
        }
    }
    Ok(())
}

/// Everything about the creature that shows or gets saved.
type All = ([String; 2], Vec<Vec3>, Vec<Vec3>);

/// Whether the files are the same, and everything is in the same place. That is worked out anew
/// from numbers that files round, more so with a slider that is not at 0, so it can be off by a
/// hair. So can the lines that tell where the points of a limb were when it was sculpted.
fn is_same(a: &All, b: &All) -> bool {
    let is_place = |line: &str| {
        let kind = line.split_whitespace().next();
        matches!(kind, Some("bone" | "spline")) && line.ends_with(')')
    };
    let lines = |all: &All| -> Vec<String> {
        let lines = all.0.iter().flat_map(|text| text.lines());
        let lines = lines.filter(|line| !is_place(line));
        lines.map(str::to_owned).collect()
    };
    let near = |a: &[Vec3], b: &[Vec3]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.distance(*b) < 5e-4)
    };
    lines(a) == lines(b) && near(&a.1, &b.1) && near(&a.2, &b.2)
}

fn all_of(studio: &Studio) -> All {
    let handles = studio.handles().iter().map(|handle| handle.position);
    let plates = studio.flesh().plates().iter().map(|plate| plate.origin);
    (
        studio.contents().unwrap(),
        handles.collect(),
        plates.collect(),
    )
}

/// Beats up one creature. Returns what went wrong, and after which edits.
fn beating(seed: u64) -> Result<(), String> {
    let (mut studio, path) = open(&seed.to_string());
    let mut dice = Dice(seed);
    let mut mask_dice = Dice(!seed);
    let mut hair_dice = Dice(!seed << 13);
    let mut web_dice = Dice(!seed << 21);
    let mut string_dice = Dice(!seed << 17);
    let mut vein_dice = Dice(!seed << 37);
    let mut bone_dice = Dice(!seed << 29);
    let mut slider_dice = Dice(!seed << 7);
    let first = all_of(&studio);
    let mut log = Vec::new();
    // These do not keep it from being beaten further.
    let mut troubles = Vec::new();
    let result = (|| {
        // Hair, webs, strings, bones and veins are more on top, so that the others are the same
        // as without them.
        let turns = (0..2 * EDITS).flat_map(|i| {
            [
                None,
                Some(Extra::Hair),
                Some(Extra::Web),
                Some(Extra::Strings),
                Some(Extra::Bones),
                Some(Extra::Vein),
            ]
            .map(|extra| (i, extra))
        });
        let is_on = |(i, extra): &(usize, Option<Extra>)| match extra {
            Some(Extra::Hair) => i % 8 == 5,
            Some(Extra::Web) => i % 8 == 3,
            Some(Extra::Strings) => i % 8 == 7,
            Some(Extra::Bones) => i % 8 == 1,
            Some(Extra::Vein) => i % 8 == 7,
            None => true,
        };
        for (i, extra) in turns.filter(is_on) {
            // One of the others between each of these.
            let (dice, edits) = match i % 4 {
                _ if extra == Some(Extra::Hair) => (&mut hair_dice, &ON_HAIR[..]),
                _ if extra == Some(Extra::Web) => (&mut web_dice, &ON_WEBS[..]),
                _ if extra == Some(Extra::Strings) => (&mut string_dice, &ON_STRINGS[..]),
                _ if extra == Some(Extra::Bones) => (&mut bone_dice, &ON_BONES[..]),
                _ if extra == Some(Extra::Vein) => (&mut vein_dice, &ON_VEINS[..]),
                1 => (&mut mask_dice, &ON_MASKS[..]),
                3 => (&mut slider_dice, &ON_SLIDERS[..]),
                _ => (&mut dice, &ALL[..]),
            };
            let edit = match i % 20 {
                19 if extra.is_none() => Edit::Reread,
                _ => dice.pick(edits).unwrap(),
            };
            let before = parts(&studio);
            let layered = on_layers(&studio);
            let was = all_of(&studio);
            let places = Places::of(&studio);
            let earlier = studio
                .handles()
                .iter()
                .map(|h| studio.armature.name(h.joint));
            let near: BTreeMap<_, _> = earlier
                .map(|name| (name.to_owned(), beyond(&studio, name)))
                .collect();
            // What sits on the bone before a joint moves when that gets thicker.
            let before_it = |name: &str| {
                let parent = studio.armature.parent_of(studio.armature.find(name)?)?;
                Some(beyond(&studio, studio.armature.name(parent)))
            };
            let beside: BTreeMap<_, _> = near
                .keys()
                .filter_map(|name| Some((name.clone(), before_it(name)?)))
                .collect();
            // The root of a limb takes along what it is on, and what lies beside that gives a
            // little. A limb that was slid onto a bone rides along when either end of it goes.
            let with_it = |name: &str| {
                let body = &studio.armature;
                let lead = reshape::attached(body, body.find(name)?);
                let others = reshape::neighbors(body, lead).into_iter();
                let pulled: Vec<_> = others.map(|(joint, _)| joint).chain([lead]).collect();
                let joints = body.joints(&Pose::default());
                let riding = joints.iter().map(|(joint, _)| *joint).filter(|joint| {
                    let [_, end] = body.bone_under(*joint);
                    end.is_some_and(|end| pulled.contains(&end))
                });
                let all = pulled.iter().copied().chain(riding);
                let all = all.flat_map(|joint| beyond(&studio, body.name(joint)));
                Some(all.collect::<BTreeSet<_>>())
            };
            let pulled: BTreeMap<_, _> = near
                .keys()
                .filter_map(|name| Some((name.clone(), with_it(name)?)))
                .collect();
            let then = steps(&studio);
            let mut made_with = brushes(&studio);
            let strokes_before = studio.strokes.clone();
            log.push(format!("{edit:?}"));
            if i % 4 != 1 || extra.is_some() {
                // As when another tool is picked.
                studio.show_masks(false);
            }
            let on = beat(&mut studio, dice, edit);
            *log.last_mut().unwrap() = format!("{edit:?} {on}");
            check(&studio, &path, false)?;
            if i % 5 == 3 {
                // From here on it has to know when it is like this again.
                studio.set_clean();
            }
            if !edit.removes() {
                let now = parts(&studio);
                let mut gone: Vec<_> = before.difference(&now).collect();
                // A layer that is deleted takes along what was made on it, and nothing else.
                if edit == Edit::MoveSlider {
                    let left = on_layers(&studio);
                    let mut deleted = layered.iter().filter(|(name, _)| !left.contains_key(*name));
                    if let Some((_, parts)) = deleted.next() {
                        gone.retain(|part| !is_one_of(part, parts));
                    }
                    // A limb that slides back into the joint it comes from has no marker there.
                    gone.retain(|part| {
                        let joint = part.strip_prefix("joint ");
                        let joint = joint.and_then(|name| studio.armature.find(name));
                        !joint.is_some_and(|joint| studio.armature.is_sprout(joint))
                    });
                }
                if !gone.is_empty() {
                    let new: Vec<_> = now.difference(&before).collect();
                    return Err(format!("{gone:?} vanished, {new:?} are new"));
                }
            }
            if matches!(edit, Edit::Undo | Edit::Redo | Edit::Mirror) {
                continue;
            }
            if edit == Edit::Reread {
                // The file has no strokes of limbs that were cut off.
                let mut strokes = strokes_before.iter();
                let is_there = |stroke: &Vec<Scar>| stroke.iter().any(|s| !s.points().is_empty());
                made_with.retain(|_| strokes.next().is_some_and(is_there));
            }
            // Clay does not turn into scars.
            for (was, is) in made_with.iter().zip(brushes(&studio)) {
                // New veins take the places of strokes that were taken off.
                let is_new = was.is_empty() && matches!(edit, Edit::GrowVeins | Edit::TuneVeins);
                if !is_new && !is.iter().all(|brush| was.contains(brush)) {
                    return Err(format!("a stroke of {was:?} became one of {is:?}"));
                }
            }
            let now = all_of(&studio);
            let around = &near;
            let near = match edit {
                Edit::Thicken => beside.get(&on),
                Edit::Stretch => pulled.get(&on),
                _ => near.get(&on),
            };
            let mut near = near.cloned().unwrap_or_default();
            if edit == Edit::Several {
                let names = on.split('"').skip(1).step_by(2);
                // The start of a limb is no joint of its own if it sits on another one.
                let names = names.map(|name| match around.contains_key(name) {
                    true => name.to_owned(),
                    false => name.replace(".0", ".1"),
                });
                near.extend(
                    names
                        .filter_map(|name| around.get(&name))
                        .flatten()
                        .cloned(),
                );
            }
            if edit == Edit::Tie {
                near.extend(between_ties(&studio));
            }
            let wrong = places.compare(&Places::of(&studio), edit, &on, &near);
            if !wrong.is_empty() {
                troubles.push(format!("{edit:?} {on}: {}", wrong.join("\n    ")));
            }
            if steps(&studio) == then {
                // The angles of a pose are rounded in the file, so the end of a long limb moves
                // a little when that is read again.
                let is_read = edit == Edit::Reread
                    && now.0 == was.0
                    && now.1.iter().zip(&was.1).all(|(a, b)| a.distance(*b) < 2e-3);
                if !is_read && !is_same(&now, &was) {
                    return Err("it changed, but there is nothing to undo".to_owned());
                }
                continue;
            }
            let done = match edit {
                // It is one step, with all the strokes in it. A file can also come back with
                // fewer strokes, because it has none of limbs that were cut off.
                Edit::MakeSlider
                | Edit::Layers
                | Edit::Reread
                | Edit::PaintHair
                | Edit::Duplicate
                | Edit::GrowVeins
                | Edit::TuneVeins => 1,
                _ => match steps(&studio).checked_sub(then) {
                    Some(done) => done,
                    None => return Err("an edit took back earlier ones".to_owned()),
                },
            };
            // The first paint of a mask goes together with the mask, in one step.
            let mut taken = 0;
            while taken < done && (taken == 0 || steps(&studio) > then) {
                studio.undo();
                taken += 1;
            }
            if !is_same(&all_of(&studio), &was) {
                return Err("undo does not bring back what was there".to_owned());
            }
            for _ in 0..taken {
                studio.redo();
            }
            if !is_same(&all_of(&studio), &now) {
                return Err("redo does not do it again".to_owned());
            }
        }
        // Clay may still lie as it did before the last edits. The file has it as it will be.
        studio.finish_clay();
        check(&studio, &path, true)?;
        while steps(&studio) > PREPARED {
            studio.undo();
        }
        studio.set_mirror(true);
        if !is_same(&all_of(&studio), &first) {
            return Err("undoing everything does not bring back the first".to_owned());
        }
        if !troubles.is_empty() {
            return Err(troubles.join("\n  "));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
    result.map_err(|why| format!("{seed}: {why}\n  after {}", log.join("\n  then ")))
}

#[test]
fn a_finished_creature_survives_a_beating() {
    let number = |name: &str| std::env::var(name).ok()?.parse::<u64>().ok();
    let seeds = match number("FLESH_BEATING") {
        Some(seed) => seed..seed + 1,
        None => 0..number("FLESH_BEATINGS").unwrap_or(2),
    };
    let next = std::sync::atomic::AtomicU64::new(seeds.start);
    let wrong = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if seed >= seeds.end {
                        return;
                    }
                    let result = std::panic::catch_unwind(|| beating(seed));
                    let result = result.unwrap_or_else(|_| Err(format!("{seed}: it crashed")));
                    if let Err(why) = &result {
                        eprintln!("{why}\n");
                    }
                    wrong.lock().unwrap().extend(result.err());
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(
        wrong.is_empty(),
        "{} went wrong\n{}",
        wrong.len(),
        wrong.join("\n\n")
    );
}

/// Saves a creature to look at it, if `FLESH_KEEP` names a folder.
pub(super) fn keep(studio: &mut Studio, name: &str) {
    if let Ok(folder) = std::env::var("FLESH_KEEP") {
        let path = Path::new(&folder).join(name).with_extension("flesh");
        studio.save_as(&path).unwrap();
    }
}

/// What each stroke was made with.
fn brushes(studio: &Studio) -> Vec<Vec<Option<Brush>>> {
    let strokes = studio.strokes.iter();
    let brushes = strokes.map(|stroke| {
        let mut brushes: Vec<_> = stroke.iter().map(|s| s.brush().map(|b| b.0)).collect();
        brushes.dedup();
        brushes
    });
    brushes.collect()
}

/// How far everything is off the skin that it sits on, and where the scars are.
fn off_skin(studio: &Studio) -> BTreeMap<String, f32> {
    let mut gaps = Places::of(studio).gaps;
    let flesh = studio.flesh();
    let scars = studio.scars().points().iter().enumerate();
    gaps.extend(scars.map(|(i, scar)| {
        let gap = flesh.distance(scar.position).value.abs();
        (format!("scar {i}"), gap)
    }));
    gaps
}

fn assert_on_skin(studio: &Studio, before: &BTreeMap<String, f32>) {
    for (name, gap) in off_skin(studio) {
        let was = before.get(&name).copied().unwrap_or(0.0);
        assert!(
            gap - was < 0.02,
            "{name} was {was} off the skin, and is {gap}"
        );
    }
}

fn assert_same_parts(studio: &Studio, names: &BTreeSet<String>) {
    let now = parts(studio);
    let differs: Vec<_> = now.symmetric_difference(names).collect();
    assert!(differs.is_empty(), "{differs:?}");
}

/// Tells what is not as it was, without printing all of it.
fn assert_as_it_was(studio: &Studio, first: &([String; 2], Vec<Vec3>, Vec<Vec3>)) {
    let now = all_of(studio);
    for (now, first) in now.0.iter().zip(&first.0) {
        let mut lines = now.lines().zip(first.lines());
        let differs = lines.find(|(now, first)| now != first);
        assert!(now == first, "{differs:?}");
    }
    assert_eq!((&now.1, &now.2), (&first.1, &first.2));
}

#[test]
fn a_ribcage_can_be_three_times_as_big() {
    let (mut studio, path) = open("ribcage");
    let (first, gaps) = (all_of(&studio), off_skin(&studio));
    keep(&mut studio, "before");
    let first = (studio.contents().unwrap(), first.1, first.2);
    let chest = studio.handle_named("body.2").unwrap();
    let place =
        |studio: &Studio, name: &str| studio.handles()[studio.handle_named(name).unwrap()].position;
    let shoulder = place(&studio, "limb_left.0") - place(&studio, "body.2");
    let reach = place(&studio, "limb_left.2") - place(&studio, "limb_left.0");
    let head = place(&studio, "body.5");
    let thick = studio.thickness(chest);
    studio.set_thickness(chest, 3.0 * thick);
    studio.drop_joint();
    keep(&mut studio, "ribcage");
    // The arms are still on its sides, and as long as they were.
    let now = place(&studio, "limb_left.0") - place(&studio, "body.2");
    assert!(
        (now.x / shoulder.x - 3.0).abs() < 0.05,
        "{now} was {shoulder}"
    );
    let arm = place(&studio, "limb_left.2") - place(&studio, "limb_left.0");
    assert!(arm.distance(reach) < 1e-3);
    assert!(place(&studio, "body.5").distance(head) < 1e-4);
    assert_on_skin(&studio, &gaps);
    studio.undo();
    assert_as_it_was(&studio, &first);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_leg_can_go_to_the_other_end() {
    let (mut studio, path) = open("leg");
    let camera = facing(&studio, 0.3, 0.0);
    let (first, gaps, names) = (all_of(&studio), off_skin(&studio), parts(&studio));
    let at = |studio: &Studio, name: &str| {
        let handle = studio.handle_named(name).unwrap();
        camera.locate(studio.handles()[handle].position)
    };
    let (from, to) = (at(&studio, "limb2_left.0"), at(&studio, "body.4"));
    let hip = studio.handle_named("limb2_left.0").unwrap();
    assert!(studio.limb_press(hip, &camera, from));
    for at in on_way(from, to, 10) {
        studio.limb_drag(&camera, at);
    }
    studio.limb_release();
    keep(&mut studio, "leg");
    assert_same_parts(&studio, &names);
    let knee = studio.handle_named("limb2_left.2").unwrap();
    assert!((studio.limb_muscle_dial(knee - 1).unwrap().value - 2.57).abs() < 0.01);
    assert_on_skin(&studio, &gaps);
    studio.undo();
    let now = all_of(&studio);
    assert!((now.0, now.1) == (first.0, first.1));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_muscled_limb_can_lose_its_middle_joint() {
    let (mut studio, path) = open("elbow");
    let (first, gaps) = (all_of(&studio), off_skin(&studio));
    let (webs, brushes) = (studio.flesh().webs().len(), brushes(&studio));
    for name in ["limb_left.1", "limb2_left.1"] {
        let joint = studio.handle_named(name).unwrap();
        assert!(studio.dissolve(joint));
        keep(&mut studio, name);
        assert_on_skin(&studio, &gaps);
        assert_eq!(self::brushes(&studio), brushes);
    }
    assert_eq!(studio.armature().straps().len(), 2);
    assert_eq!(studio.flesh().webs().len(), webs);
    studio.undo();
    studio.undo();
    assert_as_it_was(&studio, &first);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_head_can_be_squashed_flat() {
    let (mut studio, path) = open("head");
    let camera = facing(&studio, 1.2, 0.0);
    let (first, gaps, names) = (all_of(&studio), off_skin(&studio), parts(&studio));
    let middle = studio.flesh().heads()[0].posed.origin;
    let mut squashed = 0;
    for _ in 0..4 {
        // Its crown, seen from the side.
        let crown = camera.locate(middle);
        let top = (0..200).map(|i| [crown[0], crown[1] + 0.2 - 0.001 * i as f32]);
        let hits = |at: &[f32; 2]| {
            let hit = studio
                .flesh()
                .raycast(camera.eye(), camera.ray(at[0], at[1]));
            hit.is_some()
        };
        let Some(top) = top.into_iter().find(hits) else {
            break;
        };
        let top = [top[0], top[1] - 0.004];
        if studio.press_shape(&camera, camera.ray(top[0], top[1]), None) {
            for at in on_way(top, [top[0], top[1] - 0.15], 5) {
                studio.pull_shape(camera.eye(), camera.ray(at[0], at[1]));
            }
            studio.release_shape();
            squashed += 1;
        }
    }
    keep(&mut studio, "head");
    assert_eq!(squashed, 4);
    assert_same_parts(&studio, &names);
    assert_on_skin(&studio, &gaps);
    // Flat is flat, so the last pulls may have done nothing.
    assert!(steps(&studio) > PREPARED);
    while steps(&studio) > PREPARED {
        studio.undo();
    }
    assert_as_it_was(&studio, &first);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn an_arm_can_be_split_from_the_shoulder_or_the_elbow() {
    for (name, joint) in [("whole", "limb_left.0"), ("fork", "limb_left.1")] {
        let (mut studio, path) = open(name);
        let (first, gaps) = (all_of(&studio), off_skin(&studio));
        let (names, brushes) = (parts(&studio), brushes(&studio));
        let handle = studio.handle_named(joint).unwrap();
        assert_eq!(studio.cleave(handle), Ok(()));
        assert!(studio.tunes_split(joint));
        keep(&mut studio, name);
        let now = parts(&studio);
        // The skin between the two fingers on either side of the cut.
        let gone = names
            .difference(&now)
            .filter(|name| !name.starts_with("web"));
        assert_eq!(gone.count(), 0);
        // Both hands have fingers of their own, on either side of the body.
        let body = studio.armature();
        let fingers = |arm: &str| {
            let is_finger = |name: &str| name.starts_with("ray") && name.ends_with(".1");
            let hangs = |name: &str| {
                let joint = body.find(name);
                let mut above = std::iter::successors(joint, |joint| body.parent_of(*joint));
                above.any(|joint| body.name(joint).starts_with(arm))
            };
            let names = studio.handles().iter().map(|h| body.name(h.joint));
            names.filter(|name| is_finger(name) && hangs(name)).count()
        };
        let hands = ["limb_left", "limb3_left", "limb_right", "limb3_right"].map(fingers);
        assert!(hands[0] >= 2 && hands[1] >= 2, "{hands:?}");
        assert_eq!(hands[..2], hands[2..]);
        assert_eq!(self::brushes(&studio), brushes);
        assert_on_skin(&studio, &gaps);
        check(&studio, &path, true).unwrap();

        // The dials change the same split, which is still one step.
        let hand = |studio: &Studio| {
            studio.handles()[studio.handle_named("limb3_left.1").unwrap()].position
        };
        let near = hand(&studio);
        studio.set_split_dial(0, 0.6);
        studio.finish_split_dial();
        assert!(hand(&studio).distance(near) > 0.05);
        studio.undo();
        assert_as_it_was(&studio, &first);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}

#[test]
#[ignore = "only tells how long a slider takes"]
fn time_a_slider() {
    let (mut studio, path) = open("time");
    assert!(studio.start_slider(None));
    let mut dice = Dice(4);
    for edit in [Edit::Stretch, Edit::Thicken, Edit::Fat] {
        beat(&mut studio, &mut dice, edit);
    }
    studio.finish_slider("Beaten", "").unwrap();
    let timer = std::time::Instant::now();
    for i in 0..50 {
        studio.set_slider("beaten", i as f32 / 50.0);
    }
    eprintln!("a slider: {:?}", timer.elapsed() / 50);
    studio.drop_joint();
    let timer = std::time::Instant::now();
    for i in 0..50 {
        let edited = studio.document.as_mut().unwrap();
        edited.tune_sliders(&[("beaten".to_owned(), f64::from(i) / 50.0)]);
    }
    eprintln!("only the file: {:?}", timer.elapsed() / 50);
    let timer = std::time::Instant::now();
    for _ in 0..50 {
        studio.document.as_ref().unwrap().build();
    }
    eprintln!("the body: {:?}", timer.elapsed() / 50);
    let timer = std::time::Instant::now();
    for _ in 0..50 {
        studio.repose();
    }
    eprintln!("the flesh: {:?}", timer.elapsed() / 50);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
