//! Paint that says how much of something there is on each spot of the body.
//!
//! What it means is up to whoever paints it: where mist leaks out, what glows, what is wet.
//! It is kept like sculpted [`Clay`], on the body at rest, so it goes along with
//! every pose and with every change to the body.

use std::sync::Arc;

use glam::Vec3;

use crate::{Brush, Clay, Coat, Field, PosedPlate, Scar};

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
}

/// Where on the creature a [`Finish`] goes without being painted, each from 0 for not at all
/// to 100. Paint adds to that, and wiping takes away from it.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Places {
    /// Down in creases, and between what stands out.
    pub folds: u8,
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
    /// How much of all that is missing, in blotches.
    pub patchy: u8,
}

/// One of the numbers in [`Places`], and its word in the creature's file.
pub type PlaceNumber = (&'static str, fn(&mut Places) -> &mut u8);

/// What there is of each of the [`Places`] at a point, from 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Site {
    pub folds: f32,
    pub edges: f32,
    pub bone: f32,
    pub thin: f32,
    pub muscle: f32,
    pub top: f32,
    /// Which part of the blotches the point is in.
    pub blotch: f32,
}

impl Places {
    const NOWHERE: Self = Self {
        folds: 0,
        edges: 0,
        bone: 0,
        thin: 0,
        muscle: 0,
        top: 0,
        patchy: 0,
    };

    pub const ALL: [PlaceNumber; 7] = [
        ("folds", |places| &mut places.folds),
        ("edges", |places| &mut places.edges),
        ("bone", |places| &mut places.bone),
        ("thin", |places| &mut places.thin),
        ("muscle", |places| &mut places.muscle),
        ("top", |places| &mut places.top),
        ("patchy", |places| &mut places.patchy),
    ];

    /// Whether it goes nowhere by itself.
    pub fn is_nowhere(&self) -> bool {
        let all = [
            self.folds,
            self.edges,
            self.bone,
            self.thin,
            self.muscle,
            self.top,
        ];
        all == [0; 6]
    }

    /// How much there is by itself at a point like this, from 0 to 1.
    pub fn at(&self, site: &Site) -> f32 {
        let all = [
            (self.folds, site.folds),
            (self.edges, site.edges),
            (self.bone, site.bone),
            (self.thin, site.thin),
            (self.muscle, site.muscle),
            (self.top, site.top),
        ];
        // Two reasons to be somewhere are better than one, but there is no more than all.
        let missing = all.map(|(much, there)| 1.0 - 0.01 * f32::from(much) * there);
        let there = 1.0 - missing.iter().product::<f32>();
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
            let mut scars = scars.filter(|scar| scar.mask() == Some(&self.name));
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
