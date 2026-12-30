//! Muscles that belong together: ready-made ones such as a chest or a belly, and moving,
//! turning and sizing several at once.

use std::{
    f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2},
    sync::Arc,
};

use flesh_creature::{Called, Document};
use flesh_kernel::{Armature, Bulge, Field, Pattern, Root, Side, Strap, Vec3, twin_name};

use super::{
    Body, Change, Strung, Studio,
    carry::Carry,
    select::{ARROW, Gizmo, Grip, SHAKE, dot, length, minus, plus, pull_around, side_seen},
    straps::{AROUND, COUNT, around_dial, bulging_at, size, thickest_at},
};
use crate::{Dial, OrbitCamera, settings::HANG_FREE};

/// The smallest and biggest that the ring gets, in window heights, and how far it stays
/// off the muscles.
const RING: [f32; 2] = [0.115, 0.4];
/// How far the tip of an arrow stays off the end of a muscle.
const CLEAR: f32 = 0.035;
const ROOM: f32 = 1.1;
/// How much bigger, smaller, thicker or thinner one drag makes them.
const SIZES: [f32; 2] = [0.1, 10.0];
/// Shorter than this, relative to the limb that it is on, a drag lays nothing.
const SHORTEST: f32 = 0.6;
/// A drag that starts this close to the middle of the body goes right along it, relative
/// to how long it is.
const SNAPS: f32 = 0.12;
/// Two muscles are each other's twins if their ends are this close to where the mirror
/// has them, relative to how thick they are.
const ALIKE: f32 = 1.5;
/// How far apart muscles are when one becomes several, relative to how wide it is.
const BESIDE: f32 = 1.6;
/// How much thicker the rest of a group gets when it has fewer muscles.
const FATTER: f32 = 1.5;
/// The most muscles in a group.
const MOST: usize = 12;

/// What a drag with the Muscle tool lays on the body. None of them knows what it is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MuscleKind {
    /// A single one.
    #[default]
    One,
    /// Side by side, wide where the drag starts and together where it ends.
    Fan,
    /// Side by side, and as wide at both ends.
    Sheet,
    /// One after the other along the drag, each across it.
    Row,
    /// Lays none, but swells the flesh of a limb.
    Swell,
}

/// How the muscles of a kind lie at first. Lengths are relative to the drag.
struct Recipe {
    count: usize,
    /// Whether they run across the drag.
    is_across: bool,
    /// How wide they lie all together, where the drag starts and where it ends. For those
    /// that run across it, how long they are.
    spread: [f32; 2],
    /// How much of the room next to each other their flesh takes. Above 1 they overlap.
    fill: f32,
    /// How thick they are at the ends, relative to where they are thickest.
    tendon: f32,
    flat: f32,
}

/// How far down the ends of those in a row go, relative to how long they are.
const SLANT: f32 = 0.35;
/// How wide the end of one can be, relative to how far it is from the middle of its bone.
const WIDEST: f32 = 0.9;
/// Where new ones are thickest.
const BELLY: f32 = 0.45;

impl MuscleKind {
    pub const ALL: [Self; 5] = [Self::One, Self::Fan, Self::Sheet, Self::Row, Self::Swell];

    pub fn label(self) -> &'static str {
        match self {
            Self::Swell => "Swell",
            Self::One => "Single",
            Self::Fan => "Fan",
            Self::Sheet => "Sheet",
            Self::Row => "Row",
        }
    }

    /// What it is for, and where to drag.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Swell => "the flesh of a limb, to make it thicker or thinner.",
            Self::One => "from one place that it holds on to, to the other.",
            Self::Fan => "from the wide end to where they all come together.",
            Self::Sheet => "along the fibers. They lie side by side.",
            Self::Row => "along the body. They lie across that, one after the other.",
        }
    }

    fn recipe(self) -> Option<Recipe> {
        match self {
            Self::Swell => None,
            Self::One => Some(Recipe {
                count: 1,
                is_across: false,
                spread: [0.2, 0.2],
                fill: 1.0,
                tendon: 0.4,
                flat: 0.3,
            }),
            Self::Fan => Some(Recipe {
                count: 4,
                is_across: false,
                spread: [0.95, 0.25],
                fill: 1.2,
                tendon: 0.4,
                flat: 0.6,
            }),
            Self::Sheet => Some(Recipe {
                count: 4,
                is_across: false,
                spread: [0.5, 0.5],
                fill: 1.1,
                tendon: 0.5,
                flat: 0.5,
            }),
            Self::Row => Some(Recipe {
                count: 5,
                is_across: true,
                spread: [0.5, 0.5],
                fill: 0.95,
                tendon: 0.4,
                flat: 0.5,
            }),
        }
    }

    /// What the group of a new one is called, before its number.
    fn stem(self) -> &'static str {
        match self {
            Self::Swell | Self::One => "group",
            Self::Fan => "fan",
            Self::Sheet => "sheet",
            Self::Row => "row",
        }
    }
}

/// Muscles in the hand.
pub(super) struct MusclesGrab {
    before: Body,
    /// The body without strung muscles, to lay them on.
    skin: Field,
    from: [f32; 2],
    has_moved: bool,
    work: Work,
}

enum Work {
    /// New ones, from this place on the resting skin.
    Lay(Vec3),
    Move(Box<Moved>),
    /// A dial changes them.
    Tune(Tune),
}

/// Muscles that a dial changes, as they were at first.
struct Tune {
    /// One of each pair.
    straps: Vec<Strap>,
    /// All of a group from one edge to the other, if that is what is selected.
    row: Vec<Strap>,
    group: Option<Arc<str>>,
}

/// Muscles that are being moved.
struct Moved {
    /// As they were at first.
    straps: Vec<Strap>,
    /// Their ends, two by two. Only their starts or only their ends, if `end` says so.
    pattern: Pattern,
    end: Option<usize>,
    grip: Option<Grip>,
    how: How,
    /// The one that a click selects alone.
    alone: Option<Arc<str>>,
}

enum How {
    Slide {
        carry: Carry,
        /// Only this way on the image, if it is an arrow.
        way: Option<[f32; 2]>,
    },
    /// One end of all, while the other stays.
    SlideEnd {
        carry: Carry,
        far: Vec3,
    },
    Turn {
        pull: [f32; 2],
        side: f32,
    },
    Size,
}

/// The names of those that are not in the creature yet. No part can have one like it.
const NEW: &str = "new muscle ";

fn new_name(index: usize) -> Arc<str> {
    format!("{NEW}{index}").into()
}

/// How softly new ones go over into the body.
const SOFT: f32 = 0.6;

/// The last dials: how many blocks a muscle is cut into, and on which layer it is. They go in
/// whole steps.
pub(super) fn step_dials(strap: &Strap) -> [Dial; 2] {
    let dial = |label: &str, value: usize, most: usize| Dial {
        label: label.to_owned(),
        value: value as f32,
        range: [1.0, most as f32],
    };
    [
        dial("Blocks", strap.blocks, Strap::BLOCKS),
        dial("Layer", strap.layer, Strap::LAYERS),
    ]
}

/// What a dial does to one muscle. `factor` is how much bigger the first one makes it.
pub(super) fn tuned(strap: &Strap, index: usize, factor: f32, value: f32) -> Strap {
    let mut strap = strap.clone();
    let step = |most: usize| (value.round().max(1.0) as usize).min(most);
    match index {
        0 => return thickened(&strap, factor),
        1 => strap.flat = value.clamp(0.0, 1.0),
        2 => strap.deep = value.clamp(0.0, 1.0),
        3 => strap.tone = value.clamp(0.0, 1.0),
        4 => strap.soft = value.clamp(0.0, 1.0),
        5 => strap.taut = value.clamp(0.0, 1.0),
        6 => strap.free = value.clamp(0.0, 1.0),
        AROUND => strap.around = value,
        8 => return bulging_at(&strap, value),
        9 => strap.blocks = step(Strap::BLOCKS),
        _ => strap.layer = step(Strap::LAYERS),
    }
    strap
}

pub(super) fn thickened(strap: &Strap, factor: f32) -> Strap {
    let mut strap = strap.clone();
    let [thin, thick] = Strap::THICKNESS;
    strap.thickness = (strap.thickness * factor).clamp(thin, thick);
    for bulge in &mut strap.bulges {
        bulge.radius = (bulge.radius * factor).clamp(thin, thick);
    }
    strap
}

impl Studio {
    pub fn muscle_kind(&self) -> MuscleKind {
        self.muscle_kind
    }

    /// Picks what the next drag with the Muscle tool lays.
    pub fn set_muscle_kind(&mut self, kind: MuscleKind) {
        self.muscle_kind = kind;
    }

    /// The strung muscles that are selected, one or several.
    pub fn muscles(&self) -> &[Arc<str>] {
        match &self.picked_strap {
            Some(held) if self.picked_muscles.contains(held) => &self.picked_muscles,
            Some(held) => std::slice::from_ref(held),
            None => &[],
        }
    }

    /// The muscles that a strung one belongs together with, and itself.
    pub(super) fn mates(&self, name: &str) -> Vec<Arc<str>> {
        let group = self.strap_named(name).and_then(|strap| strap.group.clone());
        let straps = self.armature.straps().iter();
        let mates = straps.filter(|strap| {
            *strap.name == *name || group.is_some() && strap.group.as_ref() == group.as_ref()
        });
        mates.map(|strap| strap.name.clone()).collect()
    }

    /// Selects a strung muscle and all that belong together with it.
    pub fn pick_muscles(&mut self, name: &str) {
        self.picked_muscles = self.mates(name);
        self.picked = None;
        self.group.clear();
        self.picked_strap = self.strap_named(name).map(|strap| strap.name.clone());
    }

    /// Selects one strung muscle alone.
    pub fn pick_muscle(&mut self, name: &str) {
        self.pick_muscles(name);
        self.picked_muscles.clear();
    }

    /// Selects what a click on the muscle in hand means: all that belong together with
    /// it, or that one alone if they are selected already.
    pub fn click_muscle(&mut self, before: &[Arc<str>]) {
        let Some(name) = self.picked_strap.clone() else {
            return;
        };
        if before.len() > 1 && before.contains(&name) {
            self.pick_muscle(&name);
        } else {
            self.pick_muscles(&name);
        }
    }

    /// Selects all strung muscles with their middles in a box on the image, given by two
    /// corners.
    pub fn box_muscles(&mut self, camera: &OrbitCamera, [a, b]: [[f32; 2]; 2]) {
        let is_in = |p: Vec3| {
            let at = camera.locate(p);
            // Those on the far side are not what the box is drawn around.
            let ray = (p - camera.eye()).normalize_or_zero();
            let hit = self.seen().raycast(camera.eye(), ray);
            let far = camera.eye().distance(p);
            (0..2).all(|i| at[i] >= a[i].min(b[i]) && at[i] <= a[i].max(b[i]))
                && hit.is_none_or(|hit| camera.eye().distance(hit) > far - 0.1 * far)
        };
        let straps = self.armature.straps().iter();
        let boxed = straps.filter(|strap| {
            let line = self.strap_line(&strap.name);
            line.get(line.len() / 2).is_some_and(|p| is_in(*p))
        });
        let boxed: Vec<_> = boxed.map(|strap| strap.name.clone()).collect();
        self.picked = None;
        self.group.clear();
        self.picked_strap = boxed.last().cloned();
        self.picked_muscles = boxed;
    }

    /// Adds a muscle and those that belong together with it to the selected ones, or
    /// takes them out.
    pub fn toggle_muscles(&mut self, name: &str) {
        let mates = self.mates(name);
        let mut muscles = self.muscles().to_vec();
        if muscles.iter().any(|muscle| **muscle == *name) {
            muscles.retain(|muscle| !mates.contains(muscle));
        } else {
            muscles.extend(mates);
        }
        self.picked = None;
        self.group.clear();
        self.picked_strap = muscles.last().cloned();
        self.picked_muscles = muscles;
    }

    /// Lines to show which muscles are selected, if there are several.
    pub fn muscle_marks(&self) -> Vec<Vec<Vec3>> {
        let muscles = self.muscles();
        let several = muscles.iter().filter(|_| muscles.len() > 1);
        several.map(|muscle| self.strap_line(muscle)).collect()
    }

    pub(super) fn muscles_in_hand(&self) -> bool {
        self.in_hand.has::<MusclesGrab>()
    }

    /// The part of the gizmo that moves muscles right now.
    pub fn muscle_grip_in_hand(&self) -> Option<Grip> {
        match &self.in_hand.get::<MusclesGrab>()?.work {
            Work::Move(moved) => moved.grip,
            _ => None,
        }
    }

    /// The selected muscles, the one selected last in front. While both sides do the
    /// same, only one of each pair is here.
    fn leading_muscles(&self) -> Vec<Strap> {
        let held = self.picked_strap.iter();
        let rest = self.muscles().iter();
        let mut leaders: Vec<Strap> = Vec::new();
        let is_in = |leaders: &[Strap], name: &str| leaders.iter().any(|l| *l.name == *name);
        // Those on the side of the first one go before their twins.
        let side = self.picked_strap.as_deref().and_then(Side::of);
        let (near, far): (Vec<_>, Vec<_>) =
            held.chain(rest).partition(|name| Side::of(name) == side);
        for name in near.into_iter().chain(far) {
            let twin = self.other(name);
            if !is_in(&leaders, name)
                && twin.is_none_or(|twin| !is_in(&leaders, &twin))
                && let Some(strap) = self.strap_named(name)
            {
                leaders.push(strap.clone());
            }
        }
        leaders
    }

    /// The body as it is now, but without strung muscles.
    pub(super) fn without_straps(&self) -> Option<Field> {
        let mut bare = self.armature.clone();
        let names: Vec<_> = bare.straps().iter().map(|s| s.name.clone()).collect();
        for name in names {
            bare.remove_strap(&name);
        }
        Some(bare.compile_posed(&self.pose).ok()?.bare())
    }

    /// The gizmo of the selected muscles, on whichever side they are. Its arrows only move
    /// them.
    pub fn muscle_gizmo(&self, camera: &OrbitCamera) -> Option<Gizmo> {
        let leaders = self.leading_muscles();
        let lines: Vec<_> = leaders
            .iter()
            .flat_map(|strap| self.strap_line(&strap.name))
            .collect();
        let origin = self.middle_of(&leaders)?;
        let middle = camera.locate(origin);
        // Along the muscles and across them, as the artist sees it.
        let [from, to] = self.ends_of(&leaders).map(|end| camera.locate(end));
        let way = minus(to, from);
        let long = length(way);
        let along = match long > 1e-3 {
            true => way.map(|side| side / long),
            false => [0.0, 1.0],
        };
        let across = [-along[1], along[0]];
        let far = lines
            .iter()
            .map(|p| length(minus(camera.locate(*p), middle)));
        let ring = (ROOM * far.fold(0.0, f32::max)).clamp(RING[0], RING[1]);
        let corner = plus(along, across).map(|side| -side * ring * FRAC_1_SQRT_2);
        // The tip must not lie on the dot at the end of the muscle, or a drag of that dot would
        // move all of it. Close to it the arrow steps aside, little by little, so that it never
        // jumps.
        let near = dot(minus(to, middle), along) - ARROW;
        let aside = (CLEAR * CLEAR - near * near).max(0.0).sqrt();
        let beside = plus(middle, across.map(|side| -side * aside));
        let arrow =
            |from: [f32; 2], way: [f32; 2]| vec![from, plus(from, way.map(|side| side * ARROW))];
        Some(Gizmo {
            middle,
            arrows: vec![
                (Grip::Along, arrow(beside, along)),
                (Grip::Around, arrow(middle, across)),
            ],
            ring: Some(ring),
            knob: plus(middle, corner),
            aim: None,
            dots: Vec::new(),
        })
    }

    /// Halfway along the muscle in the middle of some. It is on that muscle, and not inside
    /// of the body between them, where the closest skin can be anywhere. Over one that is sunk
    /// it is on the skin, or it would lag behind the hand on a round limb.
    fn middle_of(&self, straps: &[Strap]) -> Option<Vec3> {
        let halves = straps.iter().filter_map(|strap| {
            let line = self.strap_line(&strap.name);
            let spans = line.windows(2).map(|ends| ends[0].distance(ends[1]));
            let mut left = 0.5 * spans.sum::<f32>();
            for (i, ends) in line.windows(2).enumerate() {
                let long = ends[0].distance(ends[1]);
                if left <= long {
                    let half = ends[0].lerp(ends[1], left / long.max(1e-9));
                    return Some(half + self.over_sunk(strap, i));
                }
                left -= long;
            }
            line.last().copied()
        });
        let halves: Vec<_> = halves.collect();
        let mean = halves.iter().sum::<Vec3>() / halves.len().max(1) as f32;
        let away = |p: &Vec3| p.distance(mean);
        halves
            .into_iter()
            .min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// From a piece of a muscle to where it would be if it were not sunk.
    fn over_sunk(&self, strap: &Strap, piece: usize) -> Vec3 {
        let name = format!("{}/strap/{piece}", strap.name);
        let part = self.flesh().part(&name).filter(|_| strap.deep > 0.0);
        part.map_or(Vec3::ZERO, |part| {
            let [_, _, out] = part.posed.frame();
            out * strap.sunk(strap.profile(0.5))
        })
    }

    /// Where several selected muscles start and where they end, on the image. One that is
    /// selected alone has its [`knots`](Self::knots).
    pub fn muscle_ends(&self, camera: &OrbitCamera) -> Vec<(Grip, [f32; 2])> {
        if self.muscles().len() < 2 {
            return Vec::new();
        }
        let [start, end] = self.ends_of(&self.leading_muscles());
        [start, end]
            .into_iter()
            .enumerate()
            .map(|(end, at)| (Grip::End(end), camera.locate(at)))
            .collect()
    }

    /// The middle of where muscles start, and of where they end.
    pub(super) fn ends_of(&self, straps: &[Strap]) -> [Vec3; 2] {
        [0, 1].map(|end| {
            let places = straps
                .iter()
                .filter_map(|strap| self.strap_ends(strap))
                .map(|ends| ends[end]);
            let places: Vec<_> = places.collect();
            places.iter().copied().sum::<Vec3>() / places.len().max(1) as f32
        })
    }

    /// Takes hold of a part of the gizmo of the selected muscles.
    pub fn muscle_grip_press(&mut self, camera: &OrbitCamera, at: [f32; 2], grip: Grip) -> bool {
        self.take_muscles(camera, at, Some(grip), None)
    }

    /// Selects the strung muscle that is here, with all that belong together with it, and
    /// takes hold of them. A click on one of those that are selected already leaves only
    /// that. Returns false if there is none.
    pub fn muscles_press(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let under = self.strap_under(camera.eye(), camera.ray(at[0], at[1]));
        let picked = || {
            let is_on = self.is_on_picked_flesh(camera, at);
            self.picked_strap.clone().filter(|_| is_on)
        };
        let Some(name) = under.or_else(picked) else {
            return false;
        };
        let was_picked = self.muscles().len() > 1 && self.muscles().contains(&name);
        if was_picked {
            self.picked_strap = Some(name.clone());
        } else {
            // One that is selected alone moves alone, and a click takes them all again.
            let is_alone = self.muscles() == [name.clone()];
            let all = self.mates(&name).len();
            if is_alone && all > 1 {
                return self.take_muscles(camera, at, None, Some(name));
            }
            self.pick_muscles(&name);
        }
        self.take_muscles(camera, at, None, was_picked.then_some(name))
    }

    fn take_muscles(
        &mut self,
        camera: &OrbitCamera,
        at: [f32; 2],
        grip: Option<Grip>,
        alone: Option<Arc<str>>,
    ) -> bool {
        let gizmo = self.muscle_gizmo(camera);
        let straps = self.leading_muscles();
        let Some(skin) = self.without_straps() else {
            return false;
        };
        let end = match grip {
            Some(Grip::End(end)) => Some(end),
            _ => None,
        };
        let middle = self.middle_of(&straps).filter(|_| end.is_none());
        let middle = middle.map(|middle| skin.at_rest(middle));
        let Some(pattern) = pattern_of(&skin, &straps, end, middle) else {
            return false;
        };
        let far = end.and_then(|end| pattern_of(&skin, &straps, Some(1 - end), None));
        let middle = skin.in_pose(pattern.middle());
        let how = match grip {
            Some(Grip::Along | Grip::Around) => {
                let arrows = gizmo.iter().flat_map(|gizmo| &gizmo.arrows);
                let mut arrow = arrows.filter(|(other, _)| Some(*other) == grip);
                let way = arrow.next().map(|(_, line)| minus(line[1], line[0]));
                How::Slide {
                    carry: Carry::new(&skin, camera, middle, at),
                    way: way.map(|way| way.map(|side| side / ARROW)),
                }
            }
            Some(Grip::Turn) => How::Turn {
                pull: pull_around(camera.locate(middle), at),
                side: side_seen(&skin, &pattern, camera),
            },
            Some(Grip::Size) => How::Size,
            Some(Grip::End(_)) => How::SlideEnd {
                carry: Carry::new(&skin, camera, middle, at),
                far: far.map_or(pattern.middle(), |far| far.middle()),
            },
            _ => How::Slide {
                carry: Carry::new(&skin, camera, middle, at),
                way: None,
            },
        };
        self.take_hold(MusclesGrab {
            before: self.body(),
            skin,
            from: at,
            has_moved: false,
            work: Work::Move(Box::new(Moved {
                straps,
                pattern,
                end,
                grip,
                how,
                alone,
            })),
        });
        true
    }

    /// Starts to lay muscles of the picked kind on the flesh that is here. Returns false
    /// if there is none, or if the kind lays nothing.
    pub fn lay_press(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        if self.muscle_kind == MuscleKind::Swell {
            return false;
        }
        let Some(skin) = self.without_straps() else {
            return false;
        };
        let Some(hit) = skin.raycast(camera.eye(), camera.ray(at[0], at[1])) else {
            return false;
        };
        self.take_hold(MusclesGrab {
            before: self.body(),
            from: at,
            has_moved: false,
            work: Work::Lay(skin.at_rest(hit)),
            skin,
        });
        true
    }

    /// Brings the muscles in hand to the pointer.
    /// They stay on the skin that they are on, unless they `leap` to what is under it.
    pub fn muscles_drag(&mut self, camera: &OrbitCamera, at: [f32; 2], leaps: bool) {
        let Some(mut grab) = self.in_hand.take::<MusclesGrab>() else {
            return;
        };
        grab.has_moved |= length(minus(at, grab.from)) > SHAKE;
        if grab.has_moved {
            let skin = &grab.skin;
            let under = |[x, y]: [f32; 2]| {
                let hit = skin.raycast(camera.eye(), camera.ray(x, y))?;
                Some(skin.at_rest(hit))
            };
            match &mut grab.work {
                Work::Lay(from) => {
                    // Off the body, they stay as they were.
                    if let Some(to) = under(at) {
                        let straps = self.laid_muscles(&grab.before.armature, skin, *from, to);
                        self.armature = grab.before.armature.clone();
                        self.add_new(straps);
                    }
                }
                Work::Move(moved) => {
                    let by = minus(at, grab.from);
                    let straps = moved.to(skin, camera, at, by, grab.from, leaps);
                    self.show_muscles(&straps);
                }
                Work::Tune(_) => {}
            }
        }
        self.take_hold(grab);
    }

    /// Shows changed muscles on the body, on both sides. They only go in the file when
    /// they are let go.
    pub(super) fn show_muscles(&mut self, straps: &[Strap]) {
        let straps: Vec<_> = straps.iter().map(|strap| self.rewound(strap)).collect();
        let twins: Vec<_> = straps
            .iter()
            .filter_map(|strap| self.twin_of_reshaped(strap))
            .collect();
        for strap in twins.iter().chain(&straps) {
            if let Some(old) = self.armature.strap_mut(&strap.name) {
                *old = strap.clone();
            }
        }
        self.repose();
    }

    /// Lets go of the muscles in hand. All of it is one step to undo.
    pub fn muscles_release(&mut self) -> Strung {
        let Some(grab) = self.in_hand.take::<MusclesGrab>() else {
            return Strung::Fine;
        };
        if !grab.has_moved && !matches!(grab.work, Work::Tune(_)) {
            match grab.work {
                // A click never makes anything. It picks up what is there.
                Work::Lay(_) => return Strung::TooShort,
                Work::Move(moved) if moved.alone.is_some() => {
                    let before = self.muscles().to_vec();
                    self.click_muscle(&before);
                    debug_assert_eq!(self.picked_strap, moved.alone);
                }
                _ => {}
            }
            return Strung::Fine;
        }
        if self.armature.straps() == grab.before.armature.straps() {
            return match grab.work {
                Work::Lay(_) => Strung::TooShort,
                _ => Strung::Fine,
            };
        }
        let kept = self.keep_muscles(&grab.before);
        if kept.is_none() {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            self.set_body(grab.before);
            self.repose();
            return Strung::Fine;
        }
        self.repose();
        self.did(Change::Shape(grab.before));
        if let Some(document) = &mut self.document {
            document.release();
        }
        Strung::Fine
    }

    /// Puts everything about the muscles that is not as it was in the file, and gives new
    /// ones names of their own.
    fn keep_muscles(&mut self, before: &Body) -> Option<()> {
        let old = before.armature.straps();
        let now = self.armature.straps().to_vec();
        let is_new = |strap: &Strap| strap.name.starts_with(NEW);
        let gone = old
            .iter()
            .filter(|old| now.iter().all(|strap| strap.name != old.name));
        let changed = now
            .iter()
            .filter(|strap| !is_new(strap) && !old.contains(strap));
        let new: Vec<_> = now.iter().filter(|strap| is_new(strap)).collect();

        let mut names: Vec<Arc<str>> = Vec::new();
        if let Some(document) = &mut self.document {
            let mut is_first = true;
            // All of it is one drag. The first of them starts that.
            let mut edit = |edit: &mut dyn FnMut(&mut Document) -> Option<String>| {
                if std::mem::take(&mut is_first) {
                    edit(document)
                } else {
                    document.also(|document| edit(document))
                }
            };
            for strap in gone {
                edit(&mut |document| document.delete_strap(&strap.name).then(String::new))?;
            }
            for strap in changed {
                edit(&mut |document| document.set_strap(strap).then(String::new))?;
            }
            let mut last: Option<(&Strap, String)> = None;
            for strap in new {
                // A twin comes right after the first of a pair.
                let twin = twin_name(&strap.name);
                let called = match (&last, Side::of(&strap.name)) {
                    (Some((other, name)), _) if twin.as_deref() == Some(&*other.name) => {
                        Called::TwinOf(name)
                    }
                    (_, Some(side)) => Called::On(side),
                    _ => Called::Alone,
                };
                let name = edit(&mut |document| document.add_strap(strap, called))?;
                names.push(name.as_str().into());
                last = Some((strap, name));
            }
            self.armature = document.build().armature?;
        } else {
            for strap in new {
                let mut numbers = (1..).map(|i| format!("muscle{i}"));
                let name = numbers.find(|name| self.strap_named(name).is_none())?;
                names.push(name.as_str().into());
                self.armature.strap_mut(&strap.name)?.name = name.into();
            }
        }
        if let Some(first) = names.first() {
            self.pick_muscles(first);
        }
        Some(())
    }

    /// The new muscles of the picked kind from one place on the resting skin to another,
    /// each with its twin if it has one. Empty if there is no room.
    fn laid_muscles(
        &self,
        old: &Armature,
        skin: &Field,
        from: Vec3,
        to: Vec3,
    ) -> Vec<(Strap, Option<Strap>)> {
        let Some(recipe) = self.muscle_kind.recipe() else {
            return Vec::new();
        };
        let limb = [from, to].map(|p| {
            let home = skin.part(&skin.bone_at_rest(p));
            home.map_or(0.0, |home| {
                let bone = &home.rest;
                p.distance(bone.start().lerp(bone.end(), bone.coords(p).t))
            })
        });
        let long = from.distance(to);
        if long < SHORTEST * limb[0].min(limb[1]) {
            return Vec::new();
        }
        // Right on the middle, both sides come out the same.
        let middle = self.armature.middle();
        let snap = |p: Vec3| match (p.x - middle).abs() < SNAPS * long {
            true => skin.settle_at_rest(Vec3::new(middle, p.y, p.z)),
            false => p,
        };
        let ends = [from, to].map(snap);
        let is_along = ends.iter().all(|p| (p.x - middle).abs() < 1e-3);
        // Across the middle, a row would lie on itself.
        let [from, to] = match is_along && self.is_mirrored() && !recipe.is_across {
            true => ends,
            false => [from, to],
        };
        let mut straps = recipe.lay(skin, from, to);
        let layer = 1 + top_layer(old, skin, &straps);
        for strap in &mut straps {
            strap.layer = layer.min(Strap::LAYERS);
            self.armature.rewind(strap, None, skin);
        }

        let stem = self.muscle_kind.stem();
        let Some(group) = free_group(old, stem) else {
            return Vec::new();
        };
        self.paired(skin, straps, &group)
    }

    /// Finds or makes the twins of new muscles, and names them all.
    fn paired(
        &self,
        skin: &Field,
        mut straps: Vec<Strap>,
        group: &str,
    ) -> Vec<(Strap, Option<Strap>)> {
        let near = |a: &Strap, b: &Strap| {
            let far = ALIKE * size(a);
            a.ends.iter().zip(&b.ends).all(|(p, q)| {
                let places = [p.place(skin), q.place(skin)];
                matches!(places, [Some(p), Some(q)] if p.distance(q) < far)
            })
        };
        let mut pairs = Vec::new();
        let mut is_whole = false;
        straps.reverse();
        while let Some(strap) = straps.pop() {
            let twin = strap.twin(&self.armature);
            let own = twin
                .as_ref()
                .and_then(|twin| straps.iter().position(|other| near(twin, other)));
            let twin = match own {
                Some(own) => {
                    is_whole = true;
                    straps.remove(own);
                    twin
                }
                None => twin.filter(|_| self.is_mirrored()),
            };
            pairs.push((strap, twin));
        }
        let mut index = 0;
        for (strap, twin) in &mut pairs {
            index += 1;
            let name = new_name(index);
            let Some(twin) = twin else {
                strap.name = name;
                strap.group = Some(group.into());
                continue;
            };
            let group = twin_name(group).map_or(group, |_| {
                let side = Side::of(group).map_or("", Side::ending);
                group.strip_suffix(side).unwrap_or(group)
            });
            let named = strap.ends.iter().find_map(|end| Side::of(&end.home));
            let places = strap.ends.iter().filter_map(|end| end.place(skin));
            let off: f32 = places.map(|p| p.x - self.armature.middle()).sum();
            let side = named.unwrap_or(Side::at(off));
            for (strap, side) in [(strap, side), (twin, side.other())] {
                strap.name = format!("{name}{}", side.ending()).into();
                strap.group = Some(match is_whole {
                    true => group.into(),
                    false => format!("{group}{}", side.ending()).into(),
                });
            }
        }
        pairs
    }

    /// The group that is selected as a whole, and its muscles from one edge to the other.
    /// `None` if it is only a part of one, or several.
    fn whole_group(&self) -> Option<(Arc<str>, Vec<Strap>)> {
        let first = self.strap_named(self.muscles().first()?)?;
        let mates = self.mates(&first.name);
        let picked = self.muscles();
        if picked.len() != mates.len() || !mates.iter().all(|mate| picked.contains(mate)) {
            return None;
        }
        let Some(group) = first.group.clone() else {
            let group = free_group(&self.armature, MuscleKind::One.stem())?;
            return Some((group.into(), vec![first.clone()]));
        };
        let straps = self.armature.straps().iter();
        let straps = straps.filter(|strap| strap.group.as_ref() == Some(&group));
        let middles = straps.filter_map(|strap| {
            let [a, b] = [&strap.ends[0], &strap.ends[1]].map(|end| end.place(self.flesh()));
            Some((a?.midpoint(b?), strap.clone()))
        });
        let mut middles: Vec<_> = middles.collect();
        // The two that are farthest apart are its edges.
        let far = |p: Vec3| {
            let most = middles.iter().map(|(q, _)| *q);
            most.max_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
        };
        let edge = far(middles.first()?.0)?;
        let way = far(edge)? - edge;
        middles.sort_by(|(a, _), (b, _)| a.dot(way).total_cmp(&b.dot(way)));
        Some((group, middles.into_iter().map(|(_, strap)| strap).collect()))
    }

    pub(super) fn is_whole_group(&self) -> bool {
        self.whole_group().is_some()
    }

    /// What can be tuned about several muscles at once.
    pub(super) fn group_dials(&self) -> Vec<Dial> {
        let straps = self.leading_muscles();
        let Some(first) = straps.first() else {
            return Vec::new();
        };
        let was = match self.in_hand.get::<MusclesGrab>().map(|grab| &grab.work) {
            Some(Work::Tune(tune)) => Some(tune),
            _ => None,
        };
        let biggest = |straps: &[Strap]| straps.iter().map(size).fold(0.001, f32::max);
        // The end of a slider must not run away from the hand.
        let most = 3.0 * biggest(was.map_or(&straps, |was| &was.straps));
        let mean =
            |value: fn(&Strap) -> f32| straps.iter().map(value).sum::<f32>() / straps.len() as f32;
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let mut dials = vec![
            dial("Size", biggest(&straps), [0.001, most]),
            dial("Flat", mean(|strap| strap.flat), [0.0, 1.0]),
            dial("Depth", mean(|strap| strap.deep), [0.0, 1.0]),
            dial("Tone", mean(|strap| strap.tone), [0.0, 1.0]),
            dial("Soft", mean(|strap| strap.soft), [0.0, 1.0]),
            dial("Tendon", mean(|strap| strap.taut), [0.0, 1.0]),
            dial(HANG_FREE, mean(|strap| strap.free), [0.0, 1.0]),
            around_dial(mean(|strap| strap.around)),
            dial("Bulge at", mean(thickest_at), [0.0, 1.0]),
        ];
        dials.extend(step_dials(first));
        if let Some((_, row)) = self.whole_group() {
            let old = was.map_or(&row, |was| &was.row);
            // One alone has no width yet.
            let old = if old.len() < 2 { &row } else { old };
            let most = 2.0 * old_width(self.flesh(), old, 0).max(old_width(self.flesh(), old, 1));
            dials.push(count_dial(row.len()));
            if row.len() < 2 {
                return dials;
            }
            dials.extend([
                dial("Start", old_width(self.flesh(), &row, 0), [0.0, most]),
                dial("End", old_width(self.flesh(), &row, 1), [0.0, most]),
            ]);
        }
        dials
    }

    pub(super) fn set_group_dial(&mut self, index: usize, value: f32) {
        if !self.in_hand.has::<MusclesGrab>() {
            let Some(skin) = self.without_straps() else {
                return;
            };
            let whole = self.whole_group();
            let (group, row) = whole.map_or((None, Vec::new()), |(group, row)| (Some(group), row));
            self.take_hold(MusclesGrab {
                before: self.body(),
                skin,
                from: [0.0; 2],
                has_moved: false,
                work: Work::Tune(Tune {
                    straps: self.leading_muscles(),
                    row,
                    group,
                }),
            });
        }
        let Some(grab) = self.in_hand.take::<MusclesGrab>() else {
            return;
        };
        if let Work::Tune(tune) = &grab.work {
            match (index, &tune.group) {
                (COUNT.., Some(group)) => {
                    let row = respread(&grab.skin, &tune.row, index - COUNT, value);
                    let new = self.paired(&grab.skin, row, group);
                    self.armature = grab.before.armature.clone();
                    for strap in &tune.row {
                        let twin = self.other(&strap.name);
                        self.armature.remove_strap(&strap.name);
                        if let Some(twin) = twin {
                            self.armature.remove_strap(&twin);
                        }
                    }
                    self.add_new(new);
                }
                (0..COUNT, _) => {
                    let biggest = tune.straps.iter().map(size).fold(0.001, f32::max);
                    let factor = value.max(0.001) / biggest;
                    let straps = tune.straps.iter();
                    let mut straps: Vec<_> =
                        straps.map(|s| tuned(s, index, factor, value)).collect();
                    for strap in straps.iter_mut().filter(|_| index == AROUND) {
                        self.wrap(strap);
                    }
                    self.show_muscles(&straps);
                }
                _ => {}
            }
        }
        self.take_hold(grab);
    }

    /// Puts muscles with their twins on the body, and selects them.
    fn add_new(&mut self, straps: Vec<(Strap, Option<Strap>)>) {
        self.picked_muscles.clear();
        for (strap, twin) in straps {
            // All of a group, but not the one that goes along on the other side.
            let is_same = twin.as_ref().is_some_and(|twin| twin.group == strap.group);
            self.picked_strap = Some(strap.name.clone());
            self.picked_muscles.push(strap.name.clone());
            self.armature.add_strap(strap);
            if let Some(twin) = twin {
                if is_same {
                    self.picked_muscles.push(twin.name.clone());
                }
                self.armature.add_strap(twin);
            }
        }
        self.repose();
    }

    /// Turns the selected muscles to run across the way they do now.
    pub fn turn_muscles(&mut self) -> bool {
        self.change_muscles(|skin, straps| {
            let mut pattern = pattern_of(skin, straps, None, None)?;
            pattern.turn(FRAC_PI_2);
            put_ends(skin, straps, &pattern, None);
            Some(())
        })
    }

    /// Makes the selected muscles start where they end, and end where they start. So the
    /// wide end of a fan comes to the other side.
    pub fn flip_muscles(&mut self) -> bool {
        self.change_muscles(|skin, straps| {
            let [start, end] = [0, 1].map(|end| pattern_of(skin, straps, Some(end), None));
            let mut ends = [start?, end?];
            let middles = [ends[0].middle(), ends[1].middle()];
            for (k, pattern) in ends.iter_mut().enumerate() {
                let [here, there] = [middles[k], middles[1 - k]];
                bring_end(pattern, skin, there, [there, here]);
                put_ends(skin, straps, pattern, Some(k));
            }
            // From the other end, the same way around is the other way.
            for strap in straps {
                strap.around = -strap.around;
            }
            Some(())
        })
    }

    /// Changes the selected muscles as one step to undo. Returns false if there are none.
    fn change_muscles(&mut self, change: impl FnOnce(&Field, &mut [Strap]) -> Option<()>) -> bool {
        let straps = self.leading_muscles();
        let Some(skin) = self.without_straps().filter(|_| !straps.is_empty()) else {
            return false;
        };
        let mut changed = straps.clone();
        if change(&skin, &mut changed).is_none() {
            return false;
        }
        self.take_hold(MusclesGrab {
            before: self.body(),
            skin,
            from: [0.0; 2],
            has_moved: true,
            work: Work::Tune(Tune {
                straps,
                row: Vec::new(),
                group: None,
            }),
        });
        self.show_muscles(&changed);
        self.muscles_release();
        true
    }

    /// Takes all selected muscles off the creature, as one step to undo. Returns false if
    /// one had to stay.
    pub fn delete_muscles(&mut self) -> bool {
        let leaders = self.leading_muscles();
        if leaders.is_empty() {
            return false;
        }
        let before = self.body();
        let mut names = Vec::new();
        for strap in &leaders {
            names.push(strap.name.clone());
            names.extend(self.other(&strap.name));
        }
        names.dedup();
        if let Some(document) = &mut self.document {
            for (i, name) in names.iter().enumerate() {
                let done = if i == 0 {
                    document.delete_strap(name)
                } else {
                    document.also(|document| document.delete_strap(name))
                };
                if !done {
                    document.cancel();
                    return false;
                }
            }
            document.release();
        }
        for name in &names {
            self.armature.remove_strap(name);
        }
        self.picked_strap = None;
        self.picked_muscles.clear();
        self.did(Change::Shape(before));
        self.repose();
        true
    }
}

/// How many muscles there are in a group.
pub(super) fn count_dial(count: usize) -> Dial {
    Dial {
        label: "Muscles".to_owned(),
        value: count as f32,
        range: [1.0, MOST as f32],
    }
}

/// A name for a group that no muscles of a body have, on neither side.
fn free_group(body: &Armature, stem: &str) -> Option<String> {
    let is_free = |group: &str| {
        body.straps().iter().all(|strap| {
            let used = strap.group.as_deref();
            used != Some(group)
                && Side::of(used.unwrap_or_default())
                    .and_then(|side| used?.strip_suffix(side.ending()))
                    != Some(group)
        })
    };
    let mut groups = (1..).map(|i| format!("{stem}{i}"));
    groups.find(|group| is_free(group))
}

/// Several side by side like one that is there, all as thick as that.
fn split_up(skin: &Field, one: &Strap, count: usize) -> Option<Vec<Strap>> {
    let [a, b] = [one.ends[0].place(skin)?, one.ends[1].place(skin)?];
    let way = (b - a).normalize_or_zero();
    let room = BESIDE * size(one) * (1.0 + 2.0 * one.flat).sqrt();
    let row = (0..count).map(|i| {
        let off = (i as f32 - 0.5 * (count - 1) as f32) * room;
        let end = |p: Vec3| {
            let across = skin.normal_at_rest(p).cross(way).normalize_or_zero();
            Root::at_rest(skin, skin.walk_at_rest(p, across * off))
        };
        Some(Strap {
            ends: [end(a)?, end(b)?],
            ..one.clone()
        })
    });
    let mut row = row.collect::<Option<Vec<_>>>()?;
    widen(skin, &mut row, 1.0);
    Some(row)
}

/// How far apart the edges of a group are where its muscles start or end.
fn old_width(flesh: &Field, row: &[Strap], end: usize) -> f32 {
    let places: Vec<_> = row
        .iter()
        .filter_map(|strap| strap.ends[end].place(flesh))
        .collect();
    places.windows(2).map(|p| p[0].distance(p[1])).sum()
}

/// A group with another number of muscles, or wider or narrower where they start or end.
fn respread(skin: &Field, row: &[Strap], what: usize, value: f32) -> Vec<Strap> {
    if let [one] = row {
        let count = (value.round().max(1.0) as usize).min(MOST);
        let several = (what == 0 && count > 1).then(|| split_up(skin, one, count));
        return several.flatten().unwrap_or_else(|| row.to_vec());
    }
    let places = |end: usize| -> Vec<Vec3> {
        let places = row.iter().filter_map(|strap| strap.ends[end].place(skin));
        places.collect()
    };
    let mut ends = [places(0), places(1)];
    if ends.iter().any(|places| places.len() != row.len()) {
        return row.to_vec();
    }
    let old = row.len() as f32;
    let mut count = row.len();
    let mut wider = [1.0; 2];
    if what == 0 {
        count = (value.round().max(1.0) as usize).min(MOST);
    } else {
        let places = &mut ends[what - 1];
        let width: f32 = places.windows(2).map(|p| p[0].distance(p[1])).sum();
        if width > 1e-3 {
            wider[what - 1] = (value / width).max(0.0);
        }
        // Ends that all meet in one point spread out again along the others.
        let is_point = width < 1e-3;
        if is_point {
            let middle = places.iter().sum::<Vec3>() / places.len() as f32;
            let other = row.iter().map(|strap| strap.ends[2 - what].place(skin));
            let other: Vec<_> = other.map(Option::unwrap_or_default).collect();
            let center = other.iter().sum::<Vec3>() / other.len() as f32;
            let across: f32 = other.windows(2).map(|p| p[0].distance(p[1])).sum();
            for (place, other) in places.iter_mut().zip(&other) {
                *place = middle + (*other - center) * (value / across.max(1e-3));
            }
        } else if let Some(mut pattern) = Pattern::over(skin, places) {
            // Never all the way, or there would be no telling which is which.
            pattern.scale((value / width).max(0.002 / width));
            for (i, place) in places.iter_mut().enumerate() {
                *place = pattern.corner(skin, i).unwrap_or(*place);
            }
        }
    }
    // More of them share the same room.
    let factor = old / count as f32;
    let spread = (0..count).filter_map(|i| {
        // From the edge of the first to the edge of the last, it is as wide as it was.
        let at = (i as f32 + 0.5) * factor - 0.5;
        let first = (at.max(0.0) as usize).min(row.len().saturating_sub(2));
        let next = (first + 1).min(row.len() - 1);
        let t = at - first as f32;
        let like = &row[if t < 0.5 { first } else { next }];
        let end = |places: &[Vec3]| {
            let place = places[first].lerp(places[next], t);
            Root::at_rest(skin, skin.settle_at_rest(place))
        };
        let [least, most] = Strap::WIDTHS;
        let wide = |end: usize| match like.wide {
            [1.0, 1.0] => 1.0,
            wide => (wide[end] * wider[end]).clamp(least, most),
        };
        Some(Strap {
            ends: [end(&ends[0])?, end(&ends[1])?],
            wide: [wide(0), wide(1)],
            // Few in the room of many would be fat sausages.
            ..thickened(like, factor.min(FATTER))
        })
    });
    spread.collect()
}

impl Moved {
    /// The muscles with the pointer at a point of the image, `by` from where it was.
    fn to(
        &mut self,
        skin: &Field,
        camera: &OrbitCamera,
        at: [f32; 2],
        by: [f32; 2],
        from: [f32; 2],
        leaps: bool,
    ) -> Vec<Strap> {
        let mut factor = 1.0;
        let middle = camera.locate(skin.in_pose(self.pattern.middle()));
        let mut pattern = self.pattern.clone();
        match &mut self.how {
            How::Slide { carry, way } => {
                let at = way.map_or(at, |way| plus(from, way.map(|side| side * dot(by, way))));
                let to = skin.at_rest(carry.to(skin, camera, at, leaps));
                self.pattern.slide_to(skin, to);
                pattern = self.pattern.clone();
            }
            How::SlideEnd { carry, far } => {
                let to = skin.at_rest(carry.to(skin, camera, at, leaps));
                bring_end(&mut self.pattern, skin, to, [*far; 2]);
                pattern = self.pattern.clone();
            }
            How::Turn { pull, side } => pattern.turn(*side * dot(by, *pull)),
            How::Size => {
                let [now, first] = [at, from].map(|at| length(minus(at, middle)));
                factor = (now / first.max(1e-3)).clamp(SIZES[0], SIZES[1]);
                pattern.scale(factor);
            }
        }
        let mut straps = self.straps.clone();
        for strap in &mut straps {
            *strap = thickened(strap, factor);
        }
        put_ends(skin, &mut straps, &pattern, self.end);
        straps
    }
}

/// The places where muscles hold on, two by two, or only one end of each. They turn around
/// their middle, or around another place.
pub(super) fn pattern_of(
    skin: &Field,
    straps: &[Strap],
    end: Option<usize>,
    middle: Option<Vec3>,
) -> Option<Pattern> {
    let ends = straps.iter().flat_map(|strap| match end {
        Some(end) => &strap.ends[end..=end],
        None => &strap.ends[..],
    });
    let ends: Option<Vec<_>> = ends.map(|end| end.place(skin)).collect();
    let ends = ends?;
    match middle {
        Some(middle) => Pattern::around(skin, middle, &ends),
        None => Pattern::over(skin, &ends),
    }
}

/// Lets muscles hold on where the corners of a pattern are now.
pub(super) fn put_ends(skin: &Field, straps: &mut [Strap], pattern: &Pattern, end: Option<usize>) {
    let ends = straps.iter_mut().flat_map(|strap| match end {
        Some(end) => &mut strap.ends[end..=end],
        None => &mut strap.ends[..],
    });
    for (i, end) in ends.enumerate() {
        let place = pattern.corner(skin, i);
        let place = place.map(|place| skin.settle_at_rest(place));
        if let Some(root) = place.and_then(|place| Root::at_rest(skin, place)) {
            *end = root;
        }
    }
}

/// Brings one end of muscles to another place, and turns it so that it faces the other end
/// as it did before. `far` is where the other end was, and where it will be.
fn bring_end(pattern: &mut Pattern, skin: &Field, to: Vec3, far: [Vec3; 2]) {
    let before = pattern.heading(pattern.middle() - far[0]);
    pattern.slide_to(skin, to);
    let after = pattern.heading(pattern.middle() - far[1]);
    pattern.turn(after - before);
}

impl Recipe {
    /// The muscles from one place on the resting skin to another, without names.
    fn lay(&self, skin: &Field, from: Vec3, to: Vec3) -> Vec<Strap> {
        let long = from.distance(to);
        let way = (to - from).normalize_or_zero();
        let out = |p: Vec3| skin.normal_at_rest(p);
        let across = |p: Vec3| out(p).cross(way).normalize_or_zero();
        // Each has as much room as the others.
        let count = self.count as f32;
        let ends = (0..self.count).map(|i| {
            let t = (i as f32 + 0.5) / count;
            if self.is_across {
                let at = skin.settle_at_rest(from.lerp(to, t));
                // To the front, where that is.
                let side = across(at);
                let front = side * side.z.signum();
                let half = 0.5 * self.spread[0] * long;
                // They run down a little, like most that go around a body.
                let slant = way * SLANT * half;
                let ends = [-front * half - slant, front * half + slant];
                ends.map(|way| skin.walk_at_rest(at, way))
            } else {
                [(from, self.spread[0]), (to, self.spread[1])]
                    .map(|(p, wide)| skin.walk_at_rest(p, across(p) * ((t - 0.5) * wide * long)))
            }
        });
        // How much room each has next to the others where it is thickest.
        let room = if self.is_across {
            long / count
        } else {
            let [start, end] = self.spread;
            (start + (end - start) * BELLY) * long / count
        };
        let aspect = 1.0 + 2.0 * self.flat;
        let thick = 0.5 * self.fill * room / aspect.sqrt();
        let straps = ends.filter_map(|[a, b]| {
            Some(Strap {
                name: "".into(),
                ends: [Root::at_rest(skin, a)?, Root::at_rest(skin, b)?],
                thickness: self.tendon * thick,
                bulges: vec![Bulge {
                    at: BELLY,
                    radius: thick,
                }],
                flat: self.flat,
                tone: 0.5,
                soft: SOFT,
                taut: 0.0,
                deep: 0.0,
                free: 0.0,
                bends: Vec::new(),
                around: 0.0,
                wide: [1.0; 2],
                blocks: 1,
                layer: 1,
                group: None,
            })
        });
        let mut straps = straps.collect::<Vec<_>>();
        if !self.is_across {
            widen(skin, &mut straps, self.fill);
        }
        straps
    }
}

/// Makes the ends of muscles that lie side by side so wide that they fill the room there,
/// however thin they are.
fn widen(skin: &Field, row: &mut [Strap], fill: f32) {
    let gaps = row.len().saturating_sub(1).max(1) as f32;
    let room = [0, 1].map(|end| old_width(skin, row, end) / gaps);
    if row.len() < 2 {
        return;
    }
    for strap in row {
        let alone = 2.0 * strap.thickness * (1.0 + 2.0 * strap.flat).sqrt();
        let [least, most] = Strap::WIDTHS;
        strap.wide = [0, 1].map(|end| {
            // On a thin bone a broad end would stick out on both sides.
            let bone = strap.ends[end].offset.with_y(0.0).length();
            let room = (fill * room[end]).min(WIDEST * bone);
            (room / alone).clamp(least, most)
        });
    }
}

/// The highest layer that muscles of the `old` body have where new ones would cross them.
/// `skin` is that body without any.
fn top_layer(old: &Armature, skin: &Field, new: &[Strap]) -> usize {
    let Ok(flesh) = old.compile() else {
        return 0;
    };
    let crossed = new.iter().filter_map(|strap| {
        let [a, b] = [&strap.ends[0], &strap.ends[1]].map(|end| end.place(skin));
        let (a, b) = (a?, b?);
        // At their ends all sorts of muscles meet.
        let along = [0.3, 0.5, 0.7].into_iter();
        let under = along.filter_map(|t| {
            let p = flesh.settle_at_rest(skin.settle_at_rest(a.lerp(b, t)));
            let (name, _) = flesh.strap_at(p)?;
            let strap = old.straps().iter().find(|strap| *strap.name == *name);
            strap.map(|strap| strap.layer)
        });
        under.max()
    });
    crossed.max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use flesh_creature::Clay;

    use super::*;
    use crate::{
        MuscleHold,
        studio::{sculpt::tests::stroke, webbing::tests::leftover_clay},
    };

    const REACH: f32 = 0.013;

    fn open(name: &str) -> (Studio, PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("torso.flesh");
        let document = Document::create_from(&path, Clay::Torso).unwrap();
        let mut studio = Studio::open(document).unwrap();
        studio.set_mirror(true);
        (studio, path)
    }

    fn reopen(path: &Path) -> Studio {
        Studio::open(Document::open(path).unwrap()).unwrap()
    }

    fn front(studio: &Studio) -> OrbitCamera {
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        camera
    }

    fn drag(studio: &mut Studio, camera: &OrbitCamera, a: [f32; 2], b: [f32; 2]) -> Strung {
        for i in 1..=4 {
            let t = i as f32 / 4.0;
            studio.muscles_drag(camera, [0, 1].map(|k| a[k] + (b[k] - a[k]) * t), false);
        }
        studio.muscles_release()
    }

    fn lay(studio: &mut Studio, kind: MuscleKind, from: Vec3, to: Vec3) -> Strung {
        let camera = front(studio);
        let [a, b] = [from, to].map(|p| camera.locate(p));
        studio.set_muscle_kind(kind);
        assert!(studio.lay_press(&camera, a));
        drag(studio, &camera, a, b)
    }

    #[test]
    fn the_end_of_a_muscle_is_never_under_the_arrow() {
        let mut studio = crate::shelf::Creature::demo().studio;
        let names: Vec<_> = studio
            .armature
            .straps()
            .iter()
            .map(|it| it.name.clone())
            .collect();
        assert!(!names.is_empty());
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let far = camera.distance;
        for name in names {
            studio.pick_muscle(&name);
            let strap = studio.strap_named(&name).unwrap().clone();
            let ends = studio.strap_ends(&strap).unwrap();
            camera.target = ends[0].midpoint(ends[1]);
            for i in 0..40 {
                camera.distance = far * (0.2 + 0.06 * i as f32);
                let gizmo = studio.muscle_gizmo(&camera).unwrap();
                let tip = gizmo.arrows[0].1[1];
                for end in ends.map(|end| camera.locate(end)) {
                    assert!(length(minus(tip, end)) > 2.0 * REACH, "{name} from {i}");
                }
                let hold = studio.muscle_hold(&camera, camera.locate(ends[1]), REACH, false);
                assert!(
                    !matches!(hold, Some(MuscleHold::Grip(_)) | None),
                    "{name} from {i}"
                );
            }
        }
    }

    #[test]
    fn sculpting_goes_along_with_a_new_muscle() {
        let (mut studio, _) = open("clay-on-muscle");
        studio.set_mirror(false);
        let camera = front(&studio);
        let (middle, size) = studio.flesh().bounding_sphere();
        let at = |x: f32, y: f32| middle + size * Vec3::new(x, y, 0.0);
        stroke(&mut studio, &camera, at(0.08, -0.05), at(0.08, 0.25), false);
        studio.finish_clay();
        lay(&mut studio, MuscleKind::One, at(0.08, -0.1), at(0.08, 0.3));
        assert!(!studio.armature.straps().is_empty());
        studio.finish_clay();
        let most = leftover_clay(
            &studio,
            [at(-0.4, -0.4), at(0.4, 0.4)]
                .map(|p| p + size * Vec3::Z * if p.x < middle.x { -0.3 } else { 0.3 }),
        );
        assert!(most < 1e-3, "{most}");
    }

    /// Drawn over the belly, a muscle goes around that. Then the hand goes on around the body
    /// with its end, one view after the other, and it winds up.
    #[test]
    fn a_muscle_winds_around_a_body_with_the_hand() {
        let (mut studio, path) = open("wrapped-around");
        let (middle, size) = studio.flesh().bounding_sphere();
        let around = |studio: &Studio| studio.picked_strap().unwrap().around;
        let level = middle + size * Vec3::Y * -0.1;
        // Where the skin is on that side of the body.
        let skin = |studio: &Studio, turn: f32, high: f32| {
            let way = Vec3::new(turn.sin(), 0.0, turn.cos());
            let from = level + size * (Vec3::Y * high + 3.0 * way);
            studio.flesh().raycast(from, -way).unwrap()
        };
        let [from, to] = [(-0.9, 0.0), (0.9, 0.05)].map(|(turn, high)| skin(&studio, turn, high));
        lay(&mut studio, MuscleKind::One, from, to);
        let first = around(&studio);
        assert!((0.2..0.45).contains(&first.abs()), "{first}");
        let name = studio.picked_strap.clone().unwrap();
        let twin = studio
            .other(&name)
            .map(|twin| studio.strap_named(&twin).unwrap().around);
        assert_eq!(twin, Some(-first));

        studio.set_mirror(false);
        let sign = first.signum();
        let mut last = first;
        let mut turn = 0.9;
        for _ in 0..5 {
            let mut camera = front(&studio);
            camera.yaw = turn + 0.6;
            let strap = studio.picked_strap().unwrap().clone();
            let end = studio.strap_ends(&strap).unwrap()[1];
            turn += 1.2;
            let to = skin(&studio, turn, 0.05);
            let [a, b] = [end, to].map(|p| camera.locate(p));
            assert!(studio.strap_press(&camera, a, REACH, false));
            for i in 1..=6 {
                let t = i as f32 / 6.0;
                studio.strap_drag(&camera, [0, 1].map(|k| a[k] + (b[k] - a[k]) * t), false);
            }
            studio.strap_release();
            let now = around(&studio);
            assert!(
                (0.08..0.35).contains(&(sign * (now - last))),
                "{last} to {now}"
            );
            last = now;
        }
        assert!(last.abs() > 1.0, "{last}");
        // All of that goes in the file.
        studio.save().unwrap();
        let saved = reopen(&path);
        assert_eq!(saved.strap_named(&name).unwrap().around, last);
        // It starts at the other end now, and still lies where it did.
        studio.pick_muscles(&name);
        assert!(studio.flip_muscles());
        assert!((around(&studio) + last).abs() < 0.02, "{}", around(&studio));

        // The slider winds it by whole turns, and all the way down it runs straight.
        let index = dial(&studio, "Wrap around");
        studio.set_strap_dial(index, 0.0);
        studio.finish_strap_dial();
        assert_eq!(around(&studio), 0.0);
        studio.set_strap_dial(index, 2.0);
        studio.finish_strap_dial();
        assert!((around(&studio) - 2.0).abs() <= 0.5, "{}", around(&studio));
    }

    /// Which of the dials has this label.
    fn dial(studio: &Studio, label: &str) -> usize {
        let dials = studio.strap_dials();
        dials.iter().position(|dial| dial.label == label).unwrap()
    }

    fn assert_even(studio: &Studio) {
        for strap in studio.armature.straps() {
            let twin = studio.other(&strap.name).unwrap();
            let lines = [&strap.name, &twin].map(|name| studio.strap_line(name));
            for (a, b) in lines[0].iter().zip(&lines[1]) {
                let there = flesh_kernel::mirrored(*a);
                assert!(there.distance(*b) < 1e-3, "{} {a} {b}", strap.name);
            }
        }
    }

    const FROM: Vec3 = Vec3::new(0.03, 0.42, 0.13);
    const TO: Vec3 = Vec3::new(0.17, 0.48, 0.05);

    #[test]
    fn a_fan_is_laid_turned_spread_undone_and_saved() {
        let (mut studio, path) = open("fan-of-muscle");
        assert_eq!(lay(&mut studio, MuscleKind::Fan, FROM, TO), Strung::Fine);
        assert_eq!(studio.armature.straps().len(), 8);
        assert_eq!(studio.muscles().len(), 4);
        assert_even(&studio);
        let laid = studio.armature.straps().to_vec();
        assert_eq!(laid[0].group.as_deref(), Some("fan1_left"));
        assert_eq!(laid[1].group.as_deref(), Some("fan1_right"));

        // A quarter turn, by the ring.
        let camera = front(&studio);
        let way = |studio: &Studio| {
            let line = studio.strap_line(&studio.muscles()[1]);
            minus(camera.locate(line[line.len() - 1]), camera.locate(line[0]))
        };
        let before = way(&studio);
        let gizmo = studio.muscle_gizmo(&camera).unwrap();
        let (m, r) = (gizmo.middle, gizmo.ring.unwrap());
        assert!(studio.muscle_grip_press(&camera, [m[0] - r, m[1]], Grip::Turn));
        for i in 0..=8 {
            // Straight on, even where the ring has turned off.
            let at = [m[0] - r, m[1] - r * FRAC_PI_2 * i as f32 / 8.0];
            studio.muscles_drag(&camera, at, false);
        }
        studio.muscles_release();
        let after = way(&studio);
        let angle = |way: [f32; 2]| way[1].atan2(way[0]);
        let turned = angle(after) - angle(before);
        assert!((turned - FRAC_PI_2).abs() < 0.35, "{turned}");
        assert_even(&studio);
        let turned = studio.armature.straps().to_vec();

        // More of them share the same room.
        let many = dial(&studio, "Muscles");
        assert_eq!(studio.strap_dials()[many].value, 4.0);
        for count in [5.0, 8.0, 6.0] {
            studio.set_strap_dial(many, count);
        }
        studio.finish_strap_dial();
        assert_eq!(studio.armature.straps().len(), 12);
        assert_eq!(studio.muscles().len(), 6);
        assert!(size(&studio.armature.straps()[0]) < size(&turned[0]));
        assert_even(&studio);
        // Wider where they start.
        let start = dial(&studio, "Start");
        let wide = studio.strap_dials()[start].value;
        studio.set_strap_dial(start, 1.5 * wide);
        studio.finish_strap_dial();
        let now = studio.strap_dials()[start].value;
        assert!((now / wide - 1.5).abs() < 0.1, "{now} {wide}");

        studio.save().unwrap();
        assert_eq!(reopen(&path).armature.straps(), studio.armature.straps());
        studio.undo();
        studio.undo();
        assert_eq!(studio.armature.straps(), turned);
        studio.undo();
        assert_eq!(studio.armature.straps(), laid);
        studio.undo();
        assert!(studio.armature.straps().is_empty() && !studio.can_undo());
        studio.redo();
        assert_eq!(studio.armature.straps(), laid);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_sheet_down_the_middle_is_one_group_in_blocks() {
        let (mut studio, path) = open("belly");
        let ends = [Vec3::new(0.004, 0.34, 0.13), Vec3::new(-0.003, 0.02, 0.13)];
        lay(&mut studio, MuscleKind::Sheet, ends[0], ends[1]);
        // Both sides are in it, so none are doubled.
        assert_eq!(studio.armature.straps().len(), 4);
        assert_eq!(studio.muscles().len(), 4);
        studio.set_strap_dial(dial(&studio, "Muscles"), 2.0);
        studio.finish_strap_dial();
        assert_eq!(studio.armature.straps().len(), 2);
        assert_even(&studio);
        studio.set_strap_dial(dial(&studio, "Blocks"), 4.0);
        studio.finish_strap_dial();
        for strap in studio.armature.straps() {
            assert_eq!(studio.flesh.strap(&strap.name).count(), 4);
            assert_eq!(strap.group.as_deref(), Some("sheet1"));
        }
        studio.save().unwrap();
        assert_eq!(reopen(&path).armature.straps(), studio.armature.straps());
        // Whole again.
        studio.set_strap_dial(dial(&studio, "Blocks"), 1.0);
        studio.finish_strap_dial();
        studio.save().unwrap();
        assert_eq!(reopen(&path).armature.straps()[0].blocks, 1);
        assert!(studio.delete_muscles());
        assert!(studio.armature.straps().is_empty());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_is_laid_across_others_lies_on_top() {
        let (mut studio, path) = open("layers");
        lay(&mut studio, MuscleKind::Fan, FROM, TO);
        let under = studio.muscles()[1].clone();
        let from = Vec3::new(0.1, 0.52, 0.1);
        lay(&mut studio, MuscleKind::Sheet, from, from - Vec3::Y * 0.2);
        let over = studio.muscles().to_vec();
        for name in &over {
            assert_eq!(studio.strap_named(name).unwrap().layer, 2, "{name}");
        }
        assert_eq!(studio.strap_named(&under).unwrap().layer, 1);
        studio.save().unwrap();
        assert_eq!(reopen(&path).armature.straps(), studio.armature.straps());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn clicks_only_select() {
        let (mut studio, path) = open("clicks");
        lay(&mut studio, MuscleKind::Fan, FROM, TO);
        let camera = front(&studio);
        let name = studio.muscles()[1].clone();
        let line = studio.strap_line(&name);
        let at = camera.locate(line[1]);
        let count = studio.undo.steps();
        studio.deselect();
        assert!(studio.muscles().is_empty() && studio.muscle_gizmo(&camera).is_none());
        // The first click takes all, the second one, and a third all again.
        for selected in [4, 1, 4] {
            assert!(studio.muscles_press(&camera, at));
            studio.muscles_release();
            assert_eq!(studio.muscles().len(), selected);
        }
        assert!(studio.lay_press(&camera, at));
        assert_eq!(studio.muscles_release(), Strung::TooShort);
        assert_eq!(studio.undo.steps(), count);
        studio.toggle_muscles(&name);
        assert!(studio.muscles().is_empty());
        studio.toggle_muscles(&name);
        assert_eq!(studio.muscles().len(), 4);

        // A drag slides them over the skin, both sides alike.
        let first = studio.strap_line(&name)[1];
        assert!(studio.muscles_press(&camera, at));
        drag(&mut studio, &camera, at, [at[0], at[1] - 0.08]);
        let moved = studio.strap_line(&name)[1];
        assert!(moved.y < first.y - 0.03, "{first} {moved}");
        assert_even(&studio);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_wrongly_laid_fan_is_put_right() {
        let (mut studio, path) = open("wrong");
        lay(&mut studio, MuscleKind::Fan, FROM, TO);
        let camera = front(&studio);
        let ends = |studio: &Studio| {
            let ends = studio.muscle_ends(&camera);
            [ends[0].1, ends[1].1]
        };
        let widths = |studio: &Studio| {
            let row = studio.whole_group().unwrap().1;
            [0, 1].map(|end| old_width(&studio.flesh, &row, end))
        };
        let ([start, end], [wide, narrow]) = (ends(&studio), widths(&studio));
        assert!(wide > 2.0 * narrow);

        // The wide side goes to where the narrow one was, and back.
        assert!(studio.flip_muscles());
        let [a, b] = ends(&studio);
        assert!(length(minus(a, end)) < 0.02 && length(minus(b, start)) < 0.02);
        let now = widths(&studio);
        assert!((now[0] / wide - 1.0).abs() < 0.3 && (now[1] / narrow - 1.0).abs() < 0.3);
        assert_even(&studio);
        studio.undo();
        assert_eq!(ends(&studio), [start, end]);

        // One end moves, and the other stays. The strands do not cross.
        let to = [end[0] - 0.02, end[1] - 0.12];
        assert_eq!(
            studio.muscle_hold(&camera, end, REACH, false),
            Some(MuscleHold::Grip(Grip::End(1)))
        );
        assert!(studio.muscle_grip_press(&camera, end, Grip::End(1)));
        drag(&mut studio, &camera, end, to);
        let [a, b] = ends(&studio);
        assert!(length(minus(a, start)) < 1e-3, "{a:?} {start:?}");
        assert!(length(minus(b, to)) < 0.02, "{b:?} {to:?}");
        assert!((widths(&studio)[1] / narrow - 1.0).abs() < 0.3);
        assert_even(&studio);

        let [a, b] = ends(&studio);
        assert!(studio.turn_muscles());
        let [c, d] = ends(&studio);
        let [was, now] = [minus(b, a), minus(d, c)];
        assert!(
            dot(was, now).abs() < 0.4 * length(was) * length(now),
            "{was:?} {now:?}"
        );
        studio.save().unwrap();
        assert_eq!(reopen(&path).armature.straps(), studio.armature.straps());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_single_one_goes_anywhere_and_becomes_several() {
        let (mut studio, path) = open("single");
        assert_eq!(lay(&mut studio, MuscleKind::One, FROM, TO), Strung::Fine);
        assert_eq!(studio.muscles().len(), 1);
        assert_eq!(studio.armature.straps().len(), 2);
        assert_eq!(studio.knots().len(), 3);
        for count in [4, 1, 3, 1] {
            let index = dial(&studio, "Muscles");
            for value in [6.0, count as f32] {
                studio.set_strap_dial(index, value);
            }
            studio.finish_strap_dial();
            assert_eq!(studio.muscles().len(), count);
            assert_eq!(studio.armature.straps().len(), 2 * count);
            assert_even(&studio);
        }
        let index = dial(&studio, "Bulge at");
        let middle = studio.knots()[1].at;
        studio.set_strap_dial(index, 0.8);
        studio.finish_strap_dial();
        assert!((studio.strap_dials()[index].value - 0.8).abs() < 0.01);
        let knots = studio.knots();
        assert!(knots[1].at.distance(knots[2].at) < 0.7 * middle.distance(knots[2].at));
        assert_even(&studio);
        // The bulge turns around with it.
        assert!(studio.flip_muscles() && studio.turn_muscles());
        assert!((studio.strap_dials()[index].value - 0.8).abs() < 0.01);
        assert_eq!(studio.muscles().len(), 1);
        assert_even(&studio);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
