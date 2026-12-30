//! Paint that says how much of something there is on each spot of the body.
//!
//! What it means is up to whoever paints it: where mist leaks out, what glows, what is wet.
//! It is kept like sculpted [`Clay`], on the body at rest, so it goes along with
//! every pose and with every change to the body.

use std::sync::Arc;

use glam::Vec3;

use crate::{Brush, Clay, Coat, Field, Gash, PosedPlate, Scar, clay::Floor};

/// What the creature looks like where a mask is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Finish {
    /// As a screen takes it (sRGB).
    pub color: [u8; 3],
    /// From dull at 0 to wet at 100.
    pub shine: u8,
    /// How much is left of the pores, from 0 to 100.
    pub pores: u8,
    /// From skin at 0 to bare metal at 100.
    pub metal: u8,
    /// Where it goes by itself.
    pub places: Places,
    pub spread: Spread,
    /// How deep it wears the surface off, from 0 for not at all to 100. Then what is inside the
    /// creature shows there and not the look itself.
    pub wears: u8,
    /// How far it stands out of the surface at 100, or is sunk into it at -100. Only textures
    /// have that, the shape stays as it is.
    pub raised: i8,
    /// From no light getting into the flesh at -100, over as it was, to all of it at 100.
    pub light: i8,
    /// Whether it leaves the color there alone.
    pub keeps_color: bool,
    /// Whether it leaves the shine, the metal and the pores there alone.
    pub keeps_shine: bool,
}

/// How a [`Finish`] spreads over its [`Places`], each from 0 to 100.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Spread {
    /// How broad the folds, edges and seams are that count.
    pub size: u8,
    /// From fading out softly to ending at once.
    pub contrast: u8,
    /// How large blotches are.
    pub blotches: u8,
    /// Another number has the blotches elsewhere.
    pub seed: u8,
}

impl Default for Spread {
    fn default() -> Self {
        Self::EVEN
    }
}

/// One of the numbers in [`Spread`], and its word in the creature's file.
pub type SpreadNumber = (&'static str, fn(&mut Spread) -> &mut u8);

impl Spread {
    const EVEN: Self = Self {
        size: 50,
        contrast: 50,
        blotches: 50,
        seed: 0,
    };

    pub const ALL: [SpreadNumber; 4] = [
        ("size", |spread| &mut spread.size),
        ("contrast", |spread| &mut spread.contrast),
        ("blotches", |spread| &mut spread.blotches),
        ("seed", |spread| &mut spread.seed),
    ];

    /// How much larger than usual something of this size is.
    pub fn scale(size: u8) -> f32 {
        4f32.powf((f32::from(size) - 50.0) / 50.0)
    }

    /// An amount from 0 to 1 with this contrast.
    pub fn contrasted(&self, much: f32) -> f32 {
        let power = 8f32.powf((f32::from(self.contrast) - 50.0) / 50.0);
        if much < 0.5 {
            0.5 * (2.0 * much).powf(power)
        } else {
            1.0 - 0.5 * (2.0 * (1.0 - much)).powf(power)
        }
    }
}

/// Where on the creature a [`Finish`] goes without being painted, each from 0 for not at all
/// to 100. Paint adds to that, and wiping takes away from it.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Places {
    /// On all there is, plates and solid limbs too.
    pub everywhere: u8,
    /// Down in creases, and between what stands out.
    pub folds: u8,
    /// Where a plate, a claw or the like meets skin or another one.
    pub seams: u8,
    /// On ridges, rims and points.
    pub edges: u8,
    /// Where bone or a plate is close below.
    pub bone: u8,
    /// Where light gets through, such as ears and webs.
    pub thin: u8,
    /// Over muscles.
    pub muscle: u8,
    /// On what faces up.
    pub top: u8,
    /// Where the paint layer below it is.
    pub below: u8,
    /// Along the edge of that one.
    pub around: u8,
    /// How much of all that is missing, in blotches. If there is nothing else, how much is missing
    /// from the whole creature.
    pub patchy: u8,
}

/// One of the numbers in [`Places`], and its word in the creature's file.
pub type PlaceNumber = (&'static str, fn(&mut Places) -> &mut u8);

/// What there is of each of the [`Places`] at a point, from 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Site {
    pub folds: f32,
    pub seams: f32,
    pub edges: f32,
    pub bone: f32,
    pub thin: f32,
    pub muscle: f32,
    pub top: f32,
    pub below: f32,
    pub around: f32,
    /// Which part of the blotches the point is in.
    pub blotch: f32,
}

impl Places {
    const NOWHERE: Self = Self {
        everywhere: 0,
        folds: 0,
        seams: 0,
        edges: 0,
        bone: 0,
        thin: 0,
        muscle: 0,
        top: 0,
        below: 0,
        around: 0,
        patchy: 0,
    };

    pub const ALL: [PlaceNumber; 11] = [
        ("everywhere", |places| &mut places.everywhere),
        ("folds", |places| &mut places.folds),
        ("seams", |places| &mut places.seams),
        ("edges", |places| &mut places.edges),
        ("bone", |places| &mut places.bone),
        ("thin", |places| &mut places.thin),
        ("muscle", |places| &mut places.muscle),
        ("top", |places| &mut places.top),
        ("below", |places| &mut places.below),
        ("around", |places| &mut places.around),
        ("patchy", |places| &mut places.patchy),
    ];

    /// Whether it goes nowhere by itself.
    pub fn is_nowhere(&self) -> bool {
        self.patchy == 0 && self.has_no_reason()
    }

    /// Whether nothing about a place draws it there. With blotches it is all over then.
    fn has_no_reason(&self) -> bool {
        let all = [
            self.everywhere,
            self.folds,
            self.seams,
            self.edges,
            self.bone,
            self.thin,
            self.muscle,
            self.top,
            self.below,
            self.around,
        ];
        all == [0; 10]
    }

    /// How much there is by itself at a point like this, from 0 to 1.
    pub fn at(&self, site: &Site) -> f32 {
        let all = [
            (self.everywhere, 1.0),
            (self.folds, site.folds),
            (self.seams, site.seams),
            (self.edges, site.edges),
            (self.bone, site.bone),
            (self.thin, site.thin),
            (self.muscle, site.muscle),
            (self.top, site.top),
            (self.below, site.below),
            (self.around, site.around),
        ];
        // Two reasons to be somewhere are better than one, but there is no more than all.
        let missing = all.map(|(much, there)| 1.0 - 0.01 * f32::from(much) * there);
        let there = match self.has_no_reason() {
            true if self.patchy > 0 => 1.0,
            _ => 1.0 - missing.iter().product::<f32>(),
        };
        let patchy = 0.01 * f32::from(self.patchy);
        let edge = (site.blotch - 0.8 * patchy) / 0.2;
        let edge = edge.clamp(0.0, 1.0);
        // Without any blotches it is everywhere.
        there * (1.0 - patchy.min(0.1) / 0.1 * (1.0 - edge * edge * (3.0 - 2.0 * edge)))
    }
}

impl Finish {
    /// Old scar tissue: pale, a bit shinier than skin, and without pores.
    pub const SCAR: Self = Self {
        color: [0x95, 0x5f, 0x57],
        shine: 64,
        pores: 0,
        metal: 0,
        places: Places::NOWHERE,
        spread: Spread::EVEN,
        wears: 0,
        raised: 0,
        light: 0,
        keeps_color: false,
        keeps_shine: false,
    };

    /// The light that its color gives off.
    pub fn light(&self) -> Vec3 {
        Vec3::from(self.color.map(|v| match f32::from(v) / 255.0 {
            v if v <= 0.040_45 => v / 12.92,
            v => ((v + 0.055) / 1.055).powf(2.4),
        }))
    }

    /// The same in the color that gives off this light.
    pub fn with_light(self, light: Vec3) -> Self {
        let color = light.to_array().map(|v| match v.clamp(0.0, 1.0) {
            v if v <= 0.003_130_8 => 12.92 * v,
            v => 1.055 * v.powf(1.0 / 2.4) - 0.055,
        });
        Self {
            color: color.map(|v| (255.0 * v).round() as u8),
            ..self
        }
    }
}

/// One mask, on the skin and on all plates. See the [module](self).
///
/// Like clay it is only a cache. The strokes are what gets saved, see [`Scar::painting`].
#[derive(Clone, Debug)]
pub struct Mask {
    name: Arc<str>,
    skin: Arc<Clay>,
    plates: Vec<Arc<Clay>>,
}

impl Mask {
    /// A mask without any paint. `rest` is the body at rest.
    pub fn new(name: Arc<str>, rest: &Field) -> Self {
        Self {
            skin: Arc::new(Clay::new(rest.clone()).for_mask(name.clone())),
            plates: Vec::new(),
            name,
        }
    }

    /// Shows those of the strokes that are for the mask of this name on the very body that some
    /// clay is on. `old` is what it was before, which makes that quick.
    pub fn over(
        clay: &Clay,
        old: Option<Self>,
        name: &Arc<str>,
        strokes: &[Vec<Scar>],
    ) -> Option<Self> {
        let body = clay.body()?;
        let old = old.filter(|old| old.name == *name && old.skin.shares_mold(clay));
        let mut mask = old.unwrap_or_else(|| Self {
            name: name.clone(),
            skin: Arc::new(clay.blank_mask(name.clone())),
            plates: Vec::new(),
        });
        mask.follow(body, strokes);
        Some(mask)
    }

    /// Where the Scar brush has left tissue that healed, and where cuts that are still open.
    /// Neither is there if there are no such strokes. `rest` is the body at rest.
    pub fn of_scars(rest: &Field, strokes: &[Vec<Scar>]) -> [Option<Self>; 2] {
        // How much of the breadth of the brush such a scar takes up. See `wound`.
        [(false, 0.55), (true, 0.4)].map(|(is_fresh, breadth)| {
            // No mask of the artist can be called that.
            let name: Arc<str> = if is_fresh { "open cuts" } else { "scar tissue" }.into();
            let paint = |scar: &Scar| match scar.brush() {
                Some((Brush::Scar, strength)) if (strength < 0.0) == is_fresh => {
                    let paint = scar.with_width(breadth * scar.width());
                    let paint = paint.with_brush(Brush::Paint, strength.abs().min(1.0));
                    Some(paint.on_mask(name.clone()))
                }
                _ => None,
            };
            let strokes: Vec<Vec<Scar>> = strokes
                .iter()
                .map(|stroke| stroke.iter().filter_map(paint).collect::<Vec<_>>())
                .filter(|stroke| !stroke.is_empty())
                .collect();
            (!strokes.is_empty()).then(|| {
                let mut mask = Self::new(name.clone(), rest);
                mask.follow(rest, &strokes);
                mask
            })
        })
    }

    /// Where paint of the mask of this name was wiped off last, whether there was any or not.
    /// `None` if it never was. `rest` is the body at rest.
    pub fn of_wiped(rest: &Field, name: &Arc<str>, strokes: &[Vec<Scar>]) -> Option<Self> {
        let turned = |scar: &Scar| match scar.brush() {
            Some((Brush::Paint, strength)) if scar.mask() == Some(name) => {
                Some(scar.clone().with_brush(Brush::Paint, -strength))
            }
            _ => None,
        };
        let strokes: Vec<Vec<Scar>> = strokes
            .iter()
            .map(|stroke| stroke.iter().filter_map(turned).collect::<Vec<_>>())
            .filter(|stroke| !stroke.is_empty())
            .collect();
        let wipes = |scar: &Scar| scar.brush().is_some_and(|(_, strength)| strength > 0.0);
        strokes.iter().flatten().any(wipes).then(|| {
            let mut mask = Self::new(name.clone(), rest);
            mask.follow(rest, &strokes);
            mask
        })
    }

    /// Whether it shows those of the strokes that are for it, and no others.
    pub fn holds(&self, strokes: &[Vec<Scar>]) -> bool {
        self.skin.holds(strokes)
    }

    /// Whether it is what [`over`](Self::over) would make of these.
    pub fn is_over(&self, clay: &Clay, strokes: &[Vec<Scar>]) -> bool {
        self.skin.shares_mold(clay) && self.skin.holds(strokes)
    }

    pub fn name(&self) -> &Arc<str> {
        &self.name
    }

    /// Makes it show those of the strokes that are for it and no others. That is quick if
    /// only the last few are different.
    pub fn follow(&mut self, rest: &Field, strokes: &[Vec<Scar>]) {
        if !self.skin.holds(strokes) {
            Arc::make_mut(&mut self.skin).follow(rest, strokes);
        }
        let painted = rest.plates().iter().filter(|plate| {
            let scars = strokes.iter().flatten();
            let mut scars =
                scars.filter(|scar| scar.mask() == Some(&self.name) || scar.is_vein_on(&self.name));
            scars.any(|scar| {
                let first = scar.points().first().and_then(|anchors| anchors.first());
                first.is_some_and(|anchor| anchor.bone == plate.name)
            })
        });
        let plates = painted.map(|plate| {
            let mut clay = self.on_plate(plate);
            if !clay.holds(strokes) || !clay.fits(rest) {
                Arc::make_mut(&mut clay).follow(rest, strokes);
            }
            clay
        });
        self.plates = plates.collect();
    }

    /// Gets ready to be painted on the skin, or on these plates. A body that has changed too
    /// much since needs all of the paint once more.
    pub fn prepare(&mut self, rest: &Field, strokes: &[Vec<Scar>], plates: &[&PosedPlate]) {
        if plates.is_empty() && !self.skin.fits(rest) {
            Arc::make_mut(&mut self.skin).follow(rest, strokes);
        }
        for plate in plates {
            if self.clay(Some(&plate.name)).is_none() {
                self.plates.push(self.on_plate(plate));
            }
        }
    }

    fn on_plate(&self, plate: &PosedPlate) -> Arc<Clay> {
        let known = self.clay(Some(&plate.name)).cloned();
        known.unwrap_or_else(|| Arc::new(Clay::on_plate(plate).for_mask(self.name.clone())))
    }

    /// The paint on a plate, or that on the skin. The heights of this clay are how much paint
    /// there is.
    pub fn clay(&self, plate: Option<&str>) -> Option<&Arc<Clay>> {
        if plate.is_none() {
            return Some(&self.skin);
        }
        let on_it = |clay: &&Arc<Clay>| clay.plate().map(|name| &**name) == plate;
        self.plates.iter().find(on_it)
    }

    /// The same to paint on.
    pub fn clay_mut(&mut self, plate: Option<&str>) -> Option<&mut Clay> {
        if plate.is_none() {
            return Some(Arc::make_mut(&mut self.skin));
        }
        let on_it = |clay: &&mut Arc<Clay>| clay.plate().map(|name| &**name) == plate;
        self.plates.iter_mut().find(on_it).map(Arc::make_mut)
    }

    /// Balls that hold all of the paint on a plate or on the skin, around the middle of each, and
    /// how large they are. For a plate they are in its own frame.
    pub fn spots(&self, plate: Option<&str>) -> (Vec<Vec3>, f32) {
        let Some(clay) = self.clay(plate).filter(|clay| !clay.is_bare()) else {
            return (Vec::new(), 0.0);
        };
        (clay.sculpted_bricks(), clay.brick_radius())
    }

    /// Whether there is no paint anywhere.
    pub fn is_blank(&self) -> bool {
        self.skin.is_bare() && self.plates.iter().all(|clay| clay.is_bare())
    }

    /// The mask on a creature in some pose.
    pub fn on<'a>(&self, field: &'a Field) -> PosedMask<'a> {
        let plates = field.plates().iter();
        PosedMask {
            field,
            skin: (!self.skin.is_bare()).then(|| Coat::new(self.skin.clone(), field)),
            plates: plates
                .map(|plate| self.clay(Some(&plate.name)).cloned())
                .collect(),
        }
    }
}

/// A [`Mask`] on a creature in some pose.
#[derive(Clone, Debug)]
pub struct PosedMask<'a> {
    field: &'a Field,
    skin: Option<Coat>,
    plates: Vec<Option<Arc<Clay>>>,
}

impl PosedMask<'_> {
    /// How much of the mask there is at a point, from 0 to 1: on the plate of this number, or
    /// on the skin. Away from the surface, the nearest place on it counts.
    pub fn at(&self, p: Vec3, plate: Option<usize>) -> f32 {
        if let Some(plate) = plate {
            let clay = self.plates.get(plate).and_then(Option::as_ref);
            return clay.map_or(0.0, |clay| {
                clay.paint_at(self.field.plates()[plate].inside(p))
            });
        }
        let q = |coat: &Coat| coat.to_mold(p, 0.0);
        let coat = self.skin.as_ref();
        coat.and_then(|coat| Some(coat.clay().paint_at(q(coat)?)))
            .unwrap_or(0.0)
    }

    /// The paint on the skin, if there is any.
    pub fn skin(&self) -> Option<&Coat> {
        self.skin.as_ref()
    }

    /// The paint on each plate that has some.
    pub fn plates(&self) -> impl Iterator<Item = &Arc<Clay>> {
        self.plates.iter().flatten().filter(|clay| !clay.is_bare())
    }
}

/// Where a layer inside a creature is, which shows in [`Cuts`].
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Within {
    /// Below the layer that is over it, and this thick.
    Depth(f32),
    /// Wherever a bone is that has a shape of its own: a plate or a solid limb.
    Bones,
    /// Wherever a muscle is.
    Muscles,
}

/// What masks for cuts are called. None of the artist's can be.
fn name() -> Arc<str> {
    "layer cuts".into()
}

/// Where strokes that [cut](Scar::cuts) went, and how the body would be without them.
#[derive(Clone, Debug)]
pub struct Cuts {
    /// Painted wherever a cut went.
    gate: Mask,
    /// All other sculpting, on the skin and on plates that have cuts.
    whole: Mask,
    /// How much of each of [`Gash::ALL`] there is.
    gash: [Option<Mask>; 3],
    rest: Field,
    /// The bones that may show in them.
    bones: Option<Arc<Floor>>,
}

impl Cuts {
    /// Where the cuts are and what they did to the skin around them.
    pub fn masks(&self) -> impl Iterator<Item = &Mask> {
        [&self.gate].into_iter().chain(self.gash.iter().flatten())
    }

    /// `None` if nothing was cut. `rest` is the body at rest.
    pub fn new(rest: &Field, strokes: &[Vec<Scar>]) -> Option<Self> {
        Self::following(rest, strokes, None, None)
    }

    /// The same, but quicker if there are cuts from a moment `before` to go on from, or the `clay`
    /// on the skin with all strokes in it.
    pub fn following(
        rest: &Field,
        strokes: &[Vec<Scar>],
        before: Option<Self>,
        clay: Option<&Clay>,
    ) -> Option<Self> {
        let bones = Floor::new(rest, strokes);
        let known = before.as_ref().and_then(|before| before.bones.clone());
        let is_same = |known: &Arc<Floor>| bones.as_ref().is_some_and(|new| new.is_like(known));
        let known = known.filter(is_same);
        let bones = known.or_else(|| bones.map(Arc::new));
        let (gate_before, whole_before, gash_before) = match before {
            Some(before) => (Some(before.gate), Some(before.whole), before.gash),
            None => (None, None, [None, None, None]),
        };
        let mut gash_before = gash_before.into_iter();
        let blank = |before: Option<Mask>| before.unwrap_or_else(|| Mask::new(name(), rest));
        let gate = |scar: &Scar| {
            // How deep it went is for the clay to say.
            let paint = scar.with_brush(Brush::Paint, 1.0).on_mask(name());
            (scar.cuts() && scar.is_clay() && scar.dose() > 0.0).then_some(paint)
        };
        let whole = |scar: &Scar| {
            // What belongs to a slider is clay of its own elsewhere. Here all is in one.
            let mut plain = scar.on_slider(None);
            plain.set_dose(scar.dose());
            (!scar.cuts() && scar.is_clay()).then_some(plain)
        };
        let keep = |keep: &dyn Fn(&Scar) -> Option<Scar>| -> Vec<Vec<Scar>> {
            let strokes = strokes.iter();
            let strokes = strokes.map(|stroke| stroke.iter().filter_map(keep).collect::<Vec<_>>());
            strokes.filter(|stroke| !stroke.is_empty()).collect()
        };
        let gates = keep(&gate);
        if gates.is_empty() {
            return None;
        }
        let gash = Gash::ALL.map(|(_, field)| {
            let before = gash_before.next().flatten();
            let much = |scar: &Scar| 0.01 * f32::from(*field(&mut scar.gash()));
            let cuts = strokes.iter().flatten().filter(|scar| scar.cuts());
            if !cuts.clone().any(|scar| much(scar) > 0.0) {
                return None;
            }
            // A later cut looks like itself, so what was there goes first.
            let mut set = Vec::new();
            for stroke in strokes {
                let again = |strength: &dyn Fn(&Scar) -> f32| -> Vec<Scar> {
                    let paints = stroke.iter().filter_map(|scar| {
                        let strength = strength(scar);
                        let paint = gate(scar).filter(|_| strength != 0.0)?;
                        // The rim is at the edge of the brush, and that is where it shows most.
                        let paint = paint.with_width(1.7 * paint.width());
                        Some(paint.with_brush(Brush::Paint, strength))
                    });
                    paints.collect()
                };
                set.extend([again(&|_| -1.0), again(&much)]);
            }
            set.retain(|stroke| !stroke.is_empty());
            let mut mask = blank(before);
            mask.follow(rest, &set);
            Some(mask)
        });
        let mut gate = blank(gate_before);
        gate.follow(rest, &gates);
        let others = keep(&whole);
        let known = whole_before.as_ref().map(|whole| (*whole.skin).clone());
        let known = known.or_else(|| clay.cloned());
        let mut skin = known.unwrap_or_else(|| Clay::new(rest.clone()));
        skin.follow(rest, &others);
        let cut = rest.plates().iter();
        let cut = cut.filter(|plate| gate.clay(Some(&plate.name)).is_some());
        let plates = cut.map(|plate| {
            let known = whole_before
                .as_ref()
                .and_then(|whole| whole.clay(Some(&plate.name)));
            let known = known.map(|clay| Clay::clone(clay));
            let mut clay = known.unwrap_or_else(|| Clay::on_plate(plate));
            clay.follow(rest, &others);
            Arc::new(clay)
        });
        let whole = Mask {
            name: name(),
            skin: Arc::new(skin),
            plates: plates.collect(),
        };
        Some(Self {
            gate,
            whole,
            gash,
            // Every point in a cut measures it several times.
            rest: rest.clone().with_shortcuts(),
            bones,
        })
    }

    /// The cuts on a creature in some pose.
    pub fn on<'a>(&'a self, field: &'a Field) -> PosedCuts<'a> {
        let plates = field.plates().iter();
        PosedCuts {
            gate: self.gate.on(field),
            gash: self
                .gash
                .each_ref()
                .map(|mask| mask.as_ref().map(|mask| mask.on(field))),
            skin: Coat::new(self.whole.skin.clone(), field),
            carved: field.coat().map(|coat| &**coat.clay()),
            plates: plates
                .map(|plate| self.whole.clay(Some(&plate.name)))
                .collect(),
            rest: &self.rest,
            bones: self.bones.as_deref(),
        }
    }
}

/// [`Cuts`] on a creature in some pose.
#[derive(Clone, Debug)]
pub struct PosedCuts<'a> {
    gate: PosedMask<'a>,
    gash: [Option<PosedMask<'a>>; 3],
    skin: Coat,
    /// The clay on the skin with the cuts in it.
    carved: Option<&'a Clay>,
    plates: Vec<Option<&'a Arc<Clay>>>,
    rest: &'a Field,
    bones: Option<&'a Floor>,
}

impl PosedCuts<'_> {
    /// Whether a point of the skin is on a bone, or in one.
    pub fn is_on_bone(&self, p: Vec3) -> bool {
        self.bones.is_some_and(|bones| {
            // Clay that was brought back to a bone is that close to it.
            let near = 0.1 * self.skin.clay().voxel();
            let q = self.skin.to_mold(p, 0.0);
            q.is_some_and(|q| bones.is_within(q, near))
        })
    }

    /// How much of each of [`Gash::ALL`] the cuts at a point have, from 0 to 1. It fades out
    /// around them.
    pub fn gash(&self, p: Vec3, plate: Option<usize>) -> [f32; 3] {
        let masks = self.gash.each_ref();
        masks.map(|mask| mask.as_ref().map_or(0.0, |mask| mask.at(p, plate)))
    }

    /// How far below the surface that was there before the cuts a point is, on the plate of this
    /// number or on the skin. It is 0 where nothing was cut, however deep other brushes went.
    pub fn depth(&self, p: Vec3, plate: Option<usize>) -> f32 {
        let is_open = self.gate.at(p, plate) > 0.0;
        if !is_open && plate.is_some() {
            return 0.0;
        }
        let height = |clay: &Clay, q: Vec3, bare: f32| match clay.is_bare() {
            true => 0.0,
            false => clay.height(q, bare, false),
        };
        match plate {
            Some(plate) => {
                let Some(Some(clay)) = self.plates.get(plate) else {
                    return 0.0;
                };
                let plate = &self.gate.field.plates()[plate];
                let bare = |p: Vec3| plate.distance(p);
                let whole = |p: Vec3, bare: f32| bare - height(clay, plate.inside(p), bare);
                climb(p, clay.voxel(), bare, whole)
            }
            None => {
                let clay = self.skin.clay();
                let Some(q) = self.skin.to_mold(p, 0.0) else {
                    return 0.0;
                };
                let bare = |q: Vec3| self.rest.bare_skin(q);
                let whole = |q: Vec3, bare: f32| bare - height(clay, q, bare);
                // The walls of a deep one are closest to skin beside it, where no brush was. So
                // a cut is also where one took clay away. Points can be off the skin, so how
                // deep they are says nothing.
                let gone = |carved: &Clay| {
                    let bare = bare(q);
                    height(clay, q, bare) - height(carved, q, bare)
                };
                if !is_open && self.carved.map_or(0.0, gone) < 0.75 * clay.voxel() {
                    return 0.0;
                }
                climb(q, clay.voxel(), bare, whole)
            }
        }
    }
}

/// How far it is from a point inside a body to its surface, straight up from the `bare` one.
/// `whole` tells how far things are from the surface with clay on it, given how far they are from
/// the bare one. Deep in, only its sign is to be trusted, because brushes work on what is near
/// them.
fn climb(
    from: Vec3,
    voxel: f32,
    bare: impl Fn(Vec3) -> f32,
    whole: impl Fn(Vec3, f32) -> f32,
) -> f32 {
    let at = |p: Vec3| whole(p, bare(p));
    let mut value = at(from);
    if value >= 0.0 {
        return 0.0;
    }
    let slope = |e: Vec3| bare(from + e * voxel) - bare(from - e * voxel);
    let up = Vec3::new(slope(Vec3::X), slope(Vec3::Y), slope(Vec3::Z));
    let Some(up) = up.try_normalize() else {
        return -value;
    };
    let (mut below, mut above) = (0.0, None);
    for _ in 0..64 {
        let next = below + (-0.3 * value).max(0.5 * voxel);
        value = at(from + up * next);
        if value >= 0.0 {
            above = Some(next);
            break;
        }
        below = next;
    }
    let Some(mut above) = above else {
        return below;
    };
    while above - below > 0.02 * voxel {
        let middle = 0.5 * (below + above);
        if at(from + up * middle) < 0.0 {
            below = middle;
        } else {
            above = middle;
        }
    }
    above
}
