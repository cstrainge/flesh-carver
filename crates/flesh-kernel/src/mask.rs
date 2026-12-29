//! Paint that says how much of something there is on each spot of the body.
//!
//! What it means is up to whoever paints it: where mist leaks out, what glows, what is wet.
//! It is kept like sculpted [`Clay`], on the body at rest, so it goes along with
//! every pose and with every change to the body.

use std::sync::Arc;

use glam::Vec3;

use crate::{Clay, Coat, Field, PosedPlate, Scar};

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
