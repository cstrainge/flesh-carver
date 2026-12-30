use std::sync::Arc;

use glam::{Quat, Vec3};
use rayon::prelude::*;

use crate::{
    Around, Brush, Coords, Detail, FeatherRow, Field, HairLook, Part, PosedPlate, Recipe, Seat,
    TaperedCapsule, Tip, mirrored,
};

/// How far a scar's relief reaches from its center line, in widths.
const REACH: f32 = 2.0;
/// Height of the swollen lips and depth of the wound between them, in widths.
const LIP: f32 = 0.2;
const DEPTH: f32 = 0.42;
/// How deep a gouge in a plate is, next to a wound in the skin.
const GOUGE: f32 = 0.5;
/// Points at each end over which a scar thins out.
const TAPER: f32 = 6.0;
/// Links that share one bounding sphere.
const CHUNK: usize = 8;

/// A stroke on a creature: a scar painted on it, some [sculpting](Self::sculpting), or a
/// [lock of hair](Self::lock).
///
/// Every point remembers its place on the bones around it, so the scar follows
/// the flesh through any pose and stays in one piece across a joint.
#[derive(Clone, Debug, PartialEq)]
pub struct Scar {
    width: f32,
    /// What it was sculpted with and how strongly. None for a scar.
    brush: Option<(Brush, f32)>,
    /// The [`Mask`](crate::Mask) that it is painted on, instead of changing the shape.
    mask: Option<Arc<str>>,
    /// Whether it is on the bones inside of the flesh, and not on the skin.
    in_bone: bool,
    /// How thick the limb was where it was made, if it grows and shrinks with that.
    girth: Option<f32>,
    /// How a lock of hair runs: how far each place along it is from its root, in the frame of
    /// what the root is on.
    hair: Option<Arc<[Vec3]>>,
    look: HairLook,
    /// The feathers on it, if it is a row of them.
    row: Option<FeatherRow>,
    /// The slider of the creature that it belongs to, and how much of it shows.
    slider: Option<Arc<str>>,
    dose: f32,
    points: Vec<Vec<Anchor>>,
    /// How hard the pen pressed at each point, up to 1. Empty if that was all the way
    /// everywhere, as with a mouse.
    presses: Vec<f32>,
    /// Whether the brush is narrower too where the pen pressed less.
    tapers: bool,
    /// Whether a [`Brush::Edge`] leaves what bulges beside it alone, see
    /// [`spares`](Self::spares).
    spares: bool,
    /// Whether it goes over into limbs that it only crosses, see [`eases`](Self::eases).
    eases: bool,
    /// Whether it opens the skin, so that what is inside shows. See [`Cuts`](crate::Cuts).
    cuts: bool,
    /// Whether it ends at the bones, see [`stops`](Self::stops).
    stops: bool,
    gash: Gash,
    /// How paint touches down. The rest of the brushes do not have one.
    tip: Tip,
    /// What a [`Brush::Own`] does.
    own: Option<Own>,
}

/// What a stroke with a brush of a plugin knows besides its points.
#[derive(Clone, Debug, PartialEq)]
struct Own {
    recipe: Arc<Recipe>,
    /// The numbers of each point after each other, as many as the recipe has names.
    numbers: Vec<f32>,
    /// Whether it is on the other side, where left is right.
    is_flipped: bool,
}

/// What the brush makes of a [cut](Scar::cuts), whatever it goes through. Each is from 0 to 100.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Gash {
    /// From sliced to torn.
    pub ragged: u8,
    /// From how it is anyway to dripping.
    pub wet: u8,
    /// From not at all to charred.
    pub burnt: u8,
}

/// One of the numbers in [`Gash`], and its word in the creature's file.
pub type GashNumber = (&'static str, fn(&mut Gash) -> &mut u8);

impl Gash {
    pub const ALL: [GashNumber; 3] = [
        ("ragged", |gash| &mut gash.ragged),
        ("wet", |gash| &mut gash.wet),
        ("burnt", |gash| &mut gash.burnt),
    ];
}

/// One bone's say in where a point goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub bone: Arc<str>,
    /// Where the bone puts the point.
    pub coords: Coords,
    /// How much this bone counts, next to the point's other anchors.
    pub weight: f32,
}

impl Scar {
    /// `width` runs from the center line to the crest of the lips.
    pub fn new(width: f32) -> Self {
        Self::from_points(width, Vec::new())
    }

    /// A stroke of sculpting. `width` runs from the middle of the brush to its edge, and
    /// `strength` from 0 to 1. Below zero it digs instead of adding.
    pub fn sculpting(brush: Brush, width: f32, strength: f32) -> Self {
        Self {
            brush: Some((brush, strength)),
            spares: brush == Brush::Edge,
            eases: brush.crosses(),
            ..Self::new(width)
        }
    }

    /// A stroke with a brush that does what a recipe says.
    pub fn own(recipe: Arc<Recipe>, width: f32, strength: f32) -> Self {
        Self {
            own: Some(Own {
                recipe,
                numbers: Vec::new(),
                is_flipped: false,
            }),
            ..Self::sculpting(Brush::Own, width, strength)
        }
    }

    /// What it does, if it has a [brush of its own](Self::own).
    pub fn recipe(&self) -> Option<&Arc<Recipe>> {
        self.own.as_ref().map(|own| &own.recipe)
    }

    /// The numbers that a point brings to the [recipe](Self::recipe).
    pub fn numbers(&self, i: usize) -> &[f32] {
        let Some(own) = &self.own else {
            return &[];
        };
        let count = own.recipe.names().len();
        own.numbers.get(i * count..(i + 1) * count).unwrap_or(&[])
    }

    /// Whether a brush of its own has left and right swapped, as on the other side of the body.
    pub fn is_flipped(&self) -> bool {
        self.own.as_ref().is_some_and(|own| own.is_flipped)
    }

    /// The same stroke with that or without.
    pub fn with_flip(mut self, is_flipped: bool) -> Self {
        if let Some(own) = &mut self.own {
            own.is_flipped = is_flipped;
        }
        self
    }

    /// Continues a stroke with a [brush of its own](Self::own) to a point, with its numbers.
    /// Those that are missing are 0.
    pub fn extend_with(&mut self, anchors: Vec<Anchor>, press: f32, numbers: &[f32]) {
        self.extend_pressed(anchors, press);
        if let Some(own) = &mut self.own {
            let count = own.recipe.names().len();
            let from = own.numbers.len() - count;
            for (own, number) in own.numbers[from..].iter_mut().zip(numbers) {
                // As a file has it, like how hard the pen presses.
                *own = if number.is_finite() {
                    (number * 1e3).round() / 1e3
                } else {
                    0.0
                };
            }
        }
    }

    /// A stroke of paint on the mask of this name. `strength` is how much of it one stroke
    /// lays down at most, up to 1. Below zero it takes paint off.
    pub fn painting(mask: Arc<str>, width: f32, strength: f32) -> Self {
        Self {
            mask: Some(mask),
            ..Self::sculpting(Brush::Paint, width, strength)
        }
    }

    /// A lock of hair as thick as `width` from its middle to its outside. `run` is where it goes
    /// in the pose of `flesh`, from its root on the skin to its tip. `fill` is how much hair is
    /// in it, from 0 for a single one to 1. `None` if it has no length.
    pub fn lock(width: f32, fill: f32, flesh: &Field, run: &[Vec3]) -> Option<Self> {
        Self::sculpting(Brush::Hair, width, fill).rerun(flesh, run)
    }

    /// The same lock of hair on another path. See [`lock`](Self::lock).
    pub fn rerun(&self, flesh: &Field, run: &[Vec3]) -> Option<Self> {
        let (root, along) = run.split_first()?;
        let anchors = match flesh.plate_at(*root) {
            Some(plate) => vec![bind_to_plate(plate, *root)],
            None => {
                let mut anchors = bind(flesh, flesh.settle(*root));
                // The first one tells which way the hair is turned.
                anchors.sort_by(|a, b| b.weight.total_cmp(&a.weight));
                anchors
            }
        };
        let back = turn_of(flesh, &anchors)?.inverse();
        let lock = Self {
            hair: Some(along.iter().map(|p| back * (*p - *root)).collect()),
            ..self.with_points(vec![anchors])
        };
        lock.is_visible().then_some(lock)
    }

    /// The same lock of hair with the same root and another way from there on, in the pose of
    /// `flesh`. `None` if what it was on is gone.
    pub fn bent(&self, flesh: &Field, run: &[Vec3]) -> Option<Self> {
        let (root, along) = run.split_first()?;
        let back = turn_of(flesh, self.points.first()?)?.inverse();
        Some(self.with_hair(along.iter().map(|p| back * (*p - *root)).collect()))
    }

    /// A lock of hair from what [`hair`](Self::hair) and [`points`](Self::points) gave.
    pub fn with_hair(&self, hair: Arc<[Vec3]>) -> Self {
        Self {
            hair: Some(hair),
            ..self.clone()
        }
    }

    /// How a lock of hair runs, from its root and in the frame of what that is on. `None` if
    /// this is something else.
    pub fn hair(&self) -> Option<&[Vec3]> {
        self.hair.as_deref()
    }

    /// What the hairs in a lock are like.
    pub fn look(&self) -> HairLook {
        self.look
    }

    /// The same lock with other hairs in it.
    pub fn with_look(&self, look: HairLook) -> Self {
        Self {
            look: look.tamed(),
            ..self.clone()
        }
    }

    /// What a row of [feathers](Self::feathers) is like, or `None` if this is something else.
    pub fn row(&self) -> Option<&FeatherRow> {
        self.row.as_ref()
    }

    /// A row of feathers from what [`row`](Self::row) and [`points`](Self::points) gave.
    pub fn with_row(&self, row: FeatherRow) -> Self {
        Self {
            row: Some(row),
            ..self.clone()
        }
    }

    /// Where a lock of hair goes in the pose of `flesh`, from its root to its tip, if nothing
    /// is in its way. Empty if this is something else, or what it was on is gone.
    pub fn run(&self, flesh: &Field) -> Vec<Vec3> {
        let around = self.around(flesh, 0.0);
        around.map_or(Vec::new(), |around| self.run_in(flesh, &around))
    }

    /// The part of the body that a lock of hair can lie on, up to `room` away from it.
    pub fn around<'a>(&self, flesh: &'a Field, room: f32) -> Option<Around<'a>> {
        let (root, _) = self.seat(flesh)?;
        let long = |hair: &Arc<[Vec3]>| hair.iter().map(|p| p.length()).fold(0.0, f32::max);
        let long = self.hair.as_ref().map_or(0.0, long);
        let room = room.max(1e-3);
        Some(flesh.around(root, long + room, room))
    }

    /// What holds the root of a lock of hair, and how that is turned. A lock that is not in the
    /// way of anything goes along with it.
    pub fn seat(&self, flesh: &Field) -> Option<(Vec3, Quat)> {
        let anchors = self.points.first()?;
        Some((place_freely(flesh, anchors)?, turn_of(flesh, anchors)?))
    }

    /// The same as [`run`](Self::run), with what is [around](Self::around) it known.
    pub fn run_in(&self, flesh: &Field, around: &Around) -> Vec<Vec3> {
        let root = self.points.first();
        let root = root.and_then(|anchors| {
            let (free, turn) = self.seat(flesh)?;
            // Where skin is rough, the way to it can lead far aside, or end in the air.
            let away = |p: Vec3| around.distance(p).abs();
            let (gap, laid) = (away(free), place(flesh, anchors)?);
            let is_there = laid.distance(free) <= 2.5 * gap + 1e-4 && away(laid) <= 1e-3;
            let root = match is_there {
                true => laid,
                false => flesh.settle_on_top(free),
            };
            Some((root, turn))
        });
        let (Some(hair), Some((root, turn))) = (&self.hair, root) else {
            return Vec::new();
        };
        let along = hair.iter().map(|p| root + turn * *p);
        std::iter::once(root).chain(along).collect()
    }

    /// Whether it changes the shape of the skin or of a plate, as a brush does. Scars, paint,
    /// hair and feathers do not.
    pub fn is_clay(&self) -> bool {
        !self.in_bone && self.is_shaping()
    }

    /// Whether it changes a shape, wherever that is.
    pub fn is_shaping(&self) -> bool {
        self.mask.is_none() && self.brush.is_some_and(|(brush, _)| !brush.grows())
    }

    /// Whether it is on the bones [inside](crate::Armature::compile_bones) of the flesh. The
    /// skin knows nothing of it then.
    pub fn is_in_bone(&self) -> bool {
        self.in_bone
    }

    /// The same stroke on the bones, or on the skin.
    pub fn put_in_bone(&self, in_bone: bool) -> Self {
        Self {
            in_bone,
            ..self.clone()
        }
    }

    /// The mask that it is painted on, or `None` if it changes the shape.
    pub fn mask(&self) -> Option<&Arc<str>> {
        self.mask.as_ref()
    }

    /// The same stroke on another mask.
    pub fn on_mask(&self, mask: Arc<str>) -> Self {
        Self {
            mask: Some(mask),
            ..self.clone()
        }
    }

    /// The slider that it comes and goes with, or `None` if it is always there.
    pub fn slider(&self) -> Option<&Arc<str>> {
        self.slider.as_ref()
    }

    /// The same stroke as part of a slider, or of none. All of it shows until
    /// [`set_dose`](Self::set_dose) says something else.
    pub fn on_slider(&self, slider: Option<Arc<str>>) -> Self {
        Self {
            slider,
            dose: 1.0,
            ..self.clone()
        }
    }

    /// How much of the stroke shows: nothing at 0, all of it at 1, and the opposite below 0.
    pub fn dose(&self) -> f32 {
        match self.brush {
            // There is no opposite of these.
            None | Some((Brush::Scar | Brush::Hair | Brush::Feathers, _)) => self.dose.max(0.0),
            Some((Brush::Paint, _)) => self.dose.clamp(0.0, 1.0),
            Some((Brush::Own, _)) if self.mask.is_some() => self.dose.clamp(0.0, 1.0),
            // Roughening skin up would be noise.
            Some((Brush::Smooth, _)) => self.dose.abs().min(1.0),
            Some(_) => self.dose,
        }
    }

    pub fn set_dose(&mut self, dose: f32) {
        self.dose = dose;
    }

    /// Whether two strokes do the same, whatever sliders they belong to.
    pub(crate) fn does_same(&self, other: &Self) -> bool {
        self.width == other.width
            && self.brush == other.brush
            && self.dose() == other.dose()
            && self.mask == other.mask
            && self.in_bone == other.in_bone
            && self.hair == other.hair
            && self.look == other.look
            && self.row == other.row
            && self.points == other.points
            && self.presses == other.presses
            && self.tapers == other.tapers
            && self.tip == other.tip
            && self.spares == other.spares
            && self.eases == other.eases
            && self.stops == other.stops
            && self.own == other.own
    }

    /// The mask that all [veins](Brush::Vein) are on by themselves, for programs that color them
    /// or let light through the skin. It can be painted on like any other.
    pub const VEINS: &str = "veins";

    /// Whether this is a vein and `mask` the one that has them all.
    pub fn is_vein_on(&self, mask: &str) -> bool {
        mask == Self::VEINS && matches!(self.brush, Some((Brush::Vein, _)))
    }

    /// What it was sculpted with and how strongly, or `None` for a scar.
    pub fn brush(&self) -> Option<(Brush, f32)> {
        self.brush
    }

    /// The same stroke, narrower where the pen presses less, or as wide everywhere.
    pub fn with_taper(&self, tapers: bool) -> Self {
        Self {
            tapers,
            ..self.clone()
        }
    }

    /// Whether it is narrower where the pen presses less.
    pub fn tapers(&self) -> bool {
        self.tapers
    }

    /// Whether a stroke of [`Brush::Edge`] hardly cuts into what bulges beside it. New ones do
    /// that. Those from before planed it all off, and have to stay the way they were.
    pub fn spares(&self) -> bool {
        self.spares
    }

    /// The same stroke with that or without.
    pub fn with_spares(&self, spares: bool) -> Self {
        Self {
            spares: spares && matches!(self.brush, Some((Brush::Edge, _))),
            ..self.clone()
        }
    }

    /// Whether clay slopes down to the thin limbs that the stroke only crosses, and is held back
    /// less the thicker they are. New ones do that. Those from before end in a cliff around each,
    /// even around an arm where it grows out of the chest, and have to stay the way they were. The
    /// same goes for steep edges of a wide stroke, which had ripples.
    /// Brushes that even out, like Smooth, leave thin limbs alone as a whole either way.
    pub fn eases(&self) -> bool {
        self.eases
    }

    /// The same stroke with that or without.
    pub fn with_ease(&self, eases: bool) -> Self {
        Self {
            eases: eases && self.brush.is_some_and(|(brush, _)| brush.crosses()),
            ..self.clone()
        }
    }

    /// The same stroke as a cut that opens the skin, or as one that only dents it.
    pub fn with_cut(&self, cuts: bool) -> Self {
        Self {
            cuts,
            ..self.clone()
        }
    }

    /// Whether what is inside shows where it dug.
    pub fn cuts(&self) -> bool {
        self.cuts
    }

    /// The same stroke as one that cannot dig into bones, or as one that goes through them.
    /// Strokes on the bones themselves always can.
    pub fn with_stop(&self, stops: bool) -> Self {
        Self {
            stops: stops && !self.in_bone,
            ..self.clone()
        }
    }

    /// Whether it ends at the bones and lays them bare, instead of going through.
    pub fn stops(&self) -> bool {
        self.stops
    }

    /// The same stroke with cuts like that.
    pub fn with_gash(&self, gash: Gash) -> Self {
        Self {
            gash,
            ..self.clone()
        }
    }

    /// What its cuts look like, if it [cuts](Self::cuts).
    pub fn gash(&self) -> Gash {
        self.gash
    }

    /// The same stroke with a brush for paint that touches down like that.
    pub fn with_tip(&self, tip: Tip) -> Self {
        Self {
            tip,
            ..self.clone()
        }
    }

    /// How its paint touches down.
    pub fn tip(&self) -> Tip {
        self.tip
    }

    /// How wide the brush is where a pen presses this hard.
    pub fn width_for(&self, press: f32) -> f32 {
        // Something always stays, or a line would have holes.
        let part = if self.tapers { 0.2 + 0.8 * press } else { 1.0 };
        self.width * part
    }

    /// The same stroke with a wider or narrower brush. Its points stay as far apart.
    pub fn with_width(&self, width: f32) -> Self {
        Self {
            width,
            ..self.clone()
        }
    }

    /// The same stroke on other parts, given by what each hold on it becomes there. Points that
    /// lose most of what holds them are left out. `None` if that leaves nothing to see.
    pub fn rehung(&self, mut on: impl FnMut(&Anchor) -> Option<Anchor>) -> Option<Self> {
        let weight = |anchors: &[Anchor]| anchors.iter().map(|a| a.weight).sum::<f32>();
        let points = self.points.iter().map(|anchors| {
            let there: Vec<_> = anchors.iter().filter_map(&mut on).collect();
            (weight(&there) > 0.5 * weight(anchors)).then_some(there)
        });
        let scar = self.with_each_point(points);
        // Half of a pull goes somewhere else.
        let is_torn = self.is_whole_only() && scar.points.len() != self.points.len();
        (scar.is_visible() && !is_torn).then_some(scar)
    }

    /// Whether it took hold of a lump and [dragged](Brush::grabs) it.
    pub fn grabs(&self) -> bool {
        self.brush.is_some_and(|(brush, _)| brush.grabs())
    }

    /// The same stroke for a body that is the other way around, where a twist to the left is
    /// one to the right, and a stamp is a mirror image.
    pub(crate) fn turned_over(mut self) -> Self {
        if let Some((Brush::Twist, strength)) = &mut self.brush {
            *strength = -*strength;
        }
        if let Some(own) = &mut self.own {
            own.is_flipped = !own.is_flipped;
        }
        if !self.tip.is_plain() {
            self.tip.is_flipped = !self.tip.is_flipped;
        }
        self
    }

    /// Whether each of its points means something else, so that none can be left out or added.
    pub fn is_whole_only(&self) -> bool {
        self.grabs() || matches!(self.brush, Some((Brush::Trim, _)))
    }

    /// The same stroke with another brush.
    pub fn with_brush(&self, brush: Brush, strength: f32) -> Self {
        Self {
            brush: Some((brush, strength)),
            own: self.own.clone().filter(|_| brush == Brush::Own),
            ..self.clone()
        }
    }

    /// The same stroke somewhere else. With another number of points, the pen presses as hard
    /// as it did that far along the stroke.
    pub fn with_points(&self, points: Vec<Vec<Anchor>>) -> Self {
        let last = |count: usize| count.saturating_sub(1) as f32;
        let step = last(self.points.len()) / last(points.len()).max(1.0);
        let press = |i: usize| {
            let at = i as f32 * step;
            let (a, b) = (self.press(at as usize), self.press(at.ceil() as usize));
            a + (b - a) * at.fract()
        };
        let presses = match self.presses.len() {
            0 => Vec::new(),
            count if count == points.len() => self.presses.clone(),
            _ => (0..points.len()).map(press).collect(),
        };
        let own = self.own.as_ref().map(|own| Own {
            numbers: (0..points.len())
                .flat_map(|i| self.numbers((i as f32 * step).round() as usize))
                .copied()
                .collect(),
            ..own.clone()
        });
        Self {
            width: self.width,
            brush: self.brush,
            mask: self.mask.clone(),
            in_bone: self.in_bone,
            girth: self.girth,
            hair: self.hair.clone(),
            look: self.look,
            row: self.row.clone(),
            slider: self.slider.clone(),
            dose: self.dose,
            points,
            presses,
            tapers: self.tapers,
            spares: self.spares,
            eases: self.eases,
            cuts: self.cuts,
            stops: self.stops,
            gash: self.gash,
            tip: self.tip,
            own,
        }
    }

    /// The same stroke with what each of its points becomes, or without those that are `None`.
    pub fn with_each_point(&self, points: impl IntoIterator<Item = Option<Vec<Anchor>>>) -> Self {
        let mut scar = self.with_points(Vec::new());
        let mut quills = Vec::new();
        for (i, anchors) in points.into_iter().enumerate() {
            if let Some(anchors) = anchors {
                scar.extend_with(anchors, self.press(i), self.numbers(i));
                let quill = self.row.as_ref().and_then(|row| row.quills.get(i));
                quills.extend(quill);
            }
        }
        if let Some(row) = &mut scar.row {
            row.quills = quills.into();
        }
        scar
    }

    /// Continues some sculpting to a point that [`Clay::bind`](crate::Clay::bind) gave.
    /// All that a brush that [grabs](Brush::grabs) needs is where it took hold and where it let go.
    pub fn extend(&mut self, anchors: Vec<Anchor>) {
        self.extend_pressed(anchors, 1.0);
    }

    /// The same for a pen that presses this hard, from 0 to 1. The brush is that much weaker.
    pub fn extend_pressed(&mut self, anchors: Vec<Anchor>, press: f32) {
        // As a file has it, so that a stroke is the same after it was saved.
        let press = (press.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        if press != 1.0 && self.presses.is_empty() {
            self.presses = vec![1.0; self.points.len()];
        }
        if press != 1.0 || !self.presses.is_empty() {
            self.presses.push(press);
        }
        if let Some(own) = &mut self.own {
            let count = own.numbers.len() + own.recipe.names().len();
            own.numbers.resize(count, 0.0);
        }
        self.points.push(anchors);
    }

    /// How hard the pen pressed at the `i`th point, from 0 to 1. A mouse always does fully.
    pub fn press(&self, i: usize) -> f32 {
        self.presses.get(i).copied().unwrap_or(1.0)
    }

    /// A scar that was painted before, from what [`points`](Self::points) gave.
    pub fn from_points(width: f32, points: Vec<Vec<Anchor>>) -> Self {
        Self {
            width,
            brush: None,
            mask: None,
            in_bone: false,
            girth: None,
            hair: None,
            look: HairLook::default(),
            row: None,
            slider: None,
            dose: 1.0,
            points,
            presses: Vec::new(),
            tapers: false,
            spares: false,
            eases: false,
            cuts: false,
            stops: false,
            gash: Gash::default(),
            tip: Tip::default(),
            own: None,
        }
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    /// How thick the limb was that it was made on, where it was made. On one that has become
    /// thicker since, all of it is bigger. `None` if it always stays as it is. See
    /// [`Clay::fitted`](crate::Clay::fitted).
    pub fn girth(&self) -> Option<f32> {
        self.girth
    }

    pub fn with_girth(&self, girth: Option<f32>) -> Self {
        Self {
            girth,
            ..self.clone()
        }
    }

    /// The bones that hold each point of the scar.
    pub fn points(&self) -> &[Vec<Anchor>] {
        &self.points
    }

    /// The best distance between points: fine enough to look smooth.
    pub fn spacing(width: f32) -> f32 {
        width * 0.5
    }

    /// Continues the scar to a point on or near the surface. `flesh` can be in
    /// any pose, but must not carry the scars themselves.
    ///
    /// A scar is either in the skin or in one plate, and does not cross over to flesh
    /// that only touches. Returns false, and leaves the point out, if it is somewhere
    /// else than the points before it.
    pub fn push(&mut self, flesh: &Field, p: Vec3) -> bool {
        let anchors = match flesh.plate_at(p) {
            Some(plate) => vec![bind_to_plate(plate, p)],
            None => bind(flesh, flesh.settle(p)),
        };
        let plate = |anchors: &[Anchor]| {
            let plate = flesh.plate(&anchors.first()?.bone);
            plate.map(|plate| plate.name.clone())
        };
        let last = self.points.last();
        let holder = |anchors: &[Anchor]| {
            let most = anchors.iter().max_by(|a, b| a.weight.total_cmp(&b.weight));
            most.map(|anchor| anchor.bone.clone())
        };
        // Flesh that only touches comes apart again, and would tear the scar in half.
        let is_whole = |last: &[Anchor]| match (holder(last), holder(&anchors)) {
            (Some(a), Some(b)) => flesh.is_whole(&a, &b, p) || flesh.web_at(p).is_some(),
            _ => true,
        };
        let fits = last.is_none_or(|last| plate(last) == plate(&anchors) && is_whole(last));
        if fits {
            self.extend(anchors);
        }
        fits
    }

    /// A scar needs two points before there is anything to see, and so does what was
    /// moved.
    pub fn is_visible(&self) -> bool {
        match self.brush {
            None => self.points.len() > 1,
            Some((brush, _)) if brush.grabs() => self.points.len() > 1,
            Some((Brush::Trim, _)) => self.points.len() == 4,
            Some((Brush::Hair, _)) => {
                let is_long = |hair: &Arc<[Vec3]>| hair.iter().any(|p| *p != Vec3::ZERO);
                !self.points.is_empty() && self.hair.as_ref().is_some_and(is_long)
            }
            // Without a line it would not know which way to open.
            Some((Brush::Feathers, _)) => self.row.as_ref().is_some_and(|row| {
                let is_long = row.quills.iter().any(|quill| quill.way != Vec3::ZERO);
                is_long && self.points.len() > 1 && row.quills.len() == self.points.len()
            }),
            Some(_) => !self.points.is_empty(),
        }
    }

    /// Forgets bones and plates that no longer exist, and points that were mostly on those. A
    /// new bone with an old name then does not bring back old scars.
    pub fn prune(&mut self, flesh: &Field) {
        let is_there = |anchor: &Anchor| {
            // The flesh does not know how a bone is divided, only whether that limb is there.
            if let Some((limb, _)) = anchor.bone.split_once('/') {
                let limbs = flesh.parts().iter().map(|part| part.name.split('.').next());
                return limbs.flatten().any(|name| name == limb);
            }
            flesh.part(&anchor.bone).is_some() || flesh.plate(&anchor.bone).is_some()
        };
        let points = std::mem::take(&mut self.points).into_iter();
        let points = points.map(|mut anchors| {
            anchors.retain(is_there);
            let weight: f32 = anchors.iter().map(|anchor| anchor.weight).sum();
            (weight > 0.5).then_some(anchors)
        });
        *self = self.with_each_point(points);
    }

    /// The same sculpting on a body whose bones or plates have changed, where it was on the
    /// creature. Both bodies are at rest and carry no clay. It comes in more than one piece
    /// if the plate that it was on does.
    pub fn moved_over(&self, old: &Field, new: &Field) -> Vec<Self> {
        if self.hair.is_some() {
            return self.moved_lock(old, new).into_iter().collect();
        }
        if self.row.is_some() {
            return self.moved_row(old, new).into_iter().collect();
        }
        if matches!(self.brush, Some((Brush::Trim, _))) {
            let points = self
                .points
                .iter()
                .filter_map(|anchors| place_freely(old, anchors));
            let points = points.map(|p| match self.points[0].first() {
                Some(anchor) if let Some(plate) = new.plate(&anchor.bone) => {
                    vec![bind_to_plate(plate, p)]
                }
                _ => bind(new, p),
            });
            let cut = self.with_points(points.collect());
            return cut.is_visible().then_some(cut).into_iter().collect();
        }
        let is_pull = self.grabs();
        let mut pieces: Vec<Self> = Vec::new();
        let mut last: Option<Arc<str>> = None;
        let mut shift = Vec3::ZERO;
        for (i, anchors) in self.points.iter().enumerate() {
            let Some(p) = place_freely(old, anchors) else {
                continue;
            };
            let is_end = is_pull && i > 0 && !pieces.is_empty();
            // Where a pull let go is off the skin, and stays as far from where it took hold.
            let plate = if is_end {
                last.as_deref().and_then(|name| new.plate(name))
            } else {
                let on = old.plate(&anchors[0].bone).map(|plate| plate.settle(p));
                on.and_then(|p| new.plate_at(p))
            };
            let anchors = match plate {
                Some(plate) => vec![bind_to_plate(plate, p)],
                None => {
                    if !is_end {
                        shift = new.settle(p) - p;
                    }
                    bind(new, p + shift)
                }
            };
            let plate = plate.map(|plate| plate.name.clone());
            if pieces.is_empty() || plate != last {
                pieces.push(self.with_points(Vec::new()));
                last = plate;
            }
            if let Some(piece) = pieces.last_mut() {
                piece.extend_pressed(anchors, self.press(i));
            }
        }
        pieces.retain(Self::is_visible);
        pieces
    }

    fn moved_lock(&self, old: &Field, new: &Field) -> Option<Self> {
        let anchors = self.points.first()?;
        let root = place_freely(old, anchors)?;
        let turn = turn_of(old, anchors)?;
        let shift = match new.plate_at(root) {
            Some(_) if old.plate(&anchors.first()?.bone).is_some() => Vec3::ZERO,
            _ => new.settle(root) - root,
        };
        let along = self.hair.iter().flat_map(|hair| hair.iter());
        let along = along.map(|p| root + shift + turn * *p);
        let run: Vec<Vec3> = std::iter::once(root + shift).chain(along).collect();
        self.rerun(new, &run)
    }

    /// The path of this lock of hair on the other side, for one that is at `root` there. The
    /// frames of bones are each other's mirror images. Those of plates are not.
    pub(crate) fn mirrored_hair(&self, plates: Option<[Quat; 2]>) -> Option<Arc<[Vec3]>> {
        let hair = self.hair.as_ref()?;
        let across = |p: &Vec3| match plates {
            Some([from, to]) => to.inverse() * mirrored(from * *p),
            None => mirrored(*p),
        };
        Some(hair.iter().map(across).collect())
    }

    /// Where the bones hold each point. `None` for those whose bones are all gone.
    pub fn places(&self, flesh: &Field) -> Vec<Option<Vec3>> {
        let points = self.points.iter();
        points.map(|anchors| place_freely(flesh, anchors)).collect()
    }

    /// Where the scar runs in the pose of `flesh`.
    ///
    /// Bones that no longer exist lose their say. A point that has lost all of
    /// them is left out.
    pub fn strand(&self, flesh: &Field) -> Strand {
        // It grows from nothing instead of fading.
        let dose = self.dose();
        if dose <= 0.0 {
            return Strand::default();
        }
        if dose != 1.0 {
            let mut scar = self.with_width(self.width * dose);
            scar.dose = 1.0;
            return scar.strand(flesh);
        }
        let mut points: Vec<ScarPoint> = Vec::with_capacity(self.points.len());
        let last = self.points.len().saturating_sub(1);
        let holder = self.points.first().and_then(|anchors| anchors.first());
        let on_plate = holder.is_some_and(|anchor| flesh.plate(&anchor.bone).is_some());
        let places = self.points.par_iter().map(|anchors| place(flesh, anchors));
        for (i, position) in places.collect::<Vec<_>>().into_iter().enumerate() {
            let Some(position) = position else {
                continue;
            };
            // Skin bunches up inside a bent joint. Points pressed together there
            // would make the width change too abruptly to trace.
            if let Some(previous) = points.last()
                && previous.position.distance(position) < 0.4 * self.width
            {
                continue;
            }
            let from_end = (i.min(last - i) as f32 / TAPER).min(1.0);
            let taper = 0.25 + 0.75 * from_end * (2.0 - from_end);
            // Uneven, because nothing that heals like this heals straight. It
            // depends only on the position in the scar, so it never shimmers.
            let i = i as f32;
            let ragged = 1.0 + 0.16 * (i * 1.31).sin() + 0.1 * (i * 0.57 + 1.0).sin();
            let point = ScarPoint {
                position,
                width: self.width * taper * ragged,
            };
            if let Some(previous) = points.last().copied().filter(|_| !on_plate) {
                self.bridge(flesh, previous, point, &mut points);
            }
            points.push(point);
        }
        Strand { points, on_plate }
    }

    /// Fills in where bulging flesh has pulled two points apart, so that the scar
    /// lies on the skin between them instead of cutting through it.
    fn bridge(&self, flesh: &Field, from: ScarPoint, to: ScarPoint, points: &mut Vec<ScarPoint>) {
        let gaps = (from.position.distance(to.position) / (1.2 * self.width)).ceil();
        let middle = from.position.midpoint(to.position);
        let bulging = flesh.squeezes().any(|fold| fold.relief(middle) > 0.0);
        // Points further apart have lost what was between them.
        if !bulging || gaps > 6.0 {
            return;
        }
        for i in 1..gaps as usize {
            let t = i as f32 / gaps;
            let position = flesh.lay_down(flesh.settle(from.position.lerp(to.position, t)));
            let crowds = |other: Vec3| other.distance(position) < 0.4 * self.width;
            let last = points.last().map_or(from.position, |point| point.position);
            if !crowds(last) && !crowds(to.position) {
                let width = from.width + (to.width - from.width) * t;
                points.push(ScarPoint { position, width });
            }
        }
    }
}

/// Which bones hold a point near the body, and where.
pub(crate) fn bind(flesh: &Field, p: Vec3) -> Vec<Anchor> {
    // The skin between two bones goes along with both, most with the nearer one.
    if let Some(web) = flesh.web_at(p) {
        let [u, _] = web.panel.coords(p);
        let bones = web.bones.iter().zip([1.0 - u, u]);
        let anchors = bones.map(|(bone, weight)| {
            let part = &flesh.parts()[*bone];
            Anchor {
                bone: part.name.clone(),
                coords: part.posed.coords(p),
                weight,
            }
        });
        return anchors.collect();
    }
    let strongest = |weights: &[(&Part, f32)]| {
        let (part, _) = weights
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("shares add up to 1");
        (*part).clone()
    };
    let owner = strongest(&flesh.weights(p, 0.0));
    // Crisp joints blend over too short a stretch for skin to follow, so the
    // scar spreads the bend over at least the thickness of the limb.
    let bone = &owner.posed;
    let radius = p.distance(bone.middle(bone.coords(p).t));
    let mut weights = flesh.weights(p, 2.0 * radius);
    // Only through a shared joint. A finger that happens to touch another must
    // not drag the other's scars along.
    weights.retain(|(part, _)| touches(&part.rest, &owner.rest));
    let total: f32 = weights.iter().map(|(_, weight)| weight).sum();
    weights
        .into_iter()
        .map(|(part, weight)| Anchor {
            bone: part.name.clone(),
            coords: part.posed.coords(p),
            weight: weight / total,
        })
        .collect()
}

/// Whether two bones share a joint.
pub(crate) fn touches(a: &TaperedCapsule, b: &TaperedCapsule) -> bool {
    [a.start(), a.end()]
        .iter()
        .any(|p| [b.start(), b.end()].iter().any(|q| p.distance(*q) < 1e-5))
}

/// Remembers a point of a plate in the plate's own frame.
pub(crate) fn bind_to_plate(plate: &PosedPlate, p: Vec3) -> Anchor {
    Anchor {
        bone: plate.name.clone(),
        coords: plate.hold(plate.inside(p)),
        weight: 1.0,
    }
}

/// Where the bones or the plate hold a point, which need not be on the skin.
pub(crate) fn place_freely(flesh: &Field, anchors: &[Anchor]) -> Option<Vec3> {
    let Anchor { bone, coords, .. } = anchors.first()?;
    if let Some(plate) = flesh.plate(bone) {
        return Some(plate.outside(plate.held(*coords)));
    }
    let mut sum = Vec3::ZERO;
    let mut total = 0.0;
    for anchor in anchors {
        if let Some(part) = flesh.part(&anchor.bone) {
            sum += part.posed.point(anchor.coords) * anchor.weight;
            total += anchor.weight;
        }
    }
    (total > 0.0).then(|| sum / total)
}

/// How what holds a point is turned in the world. Where bones share it, it turns as far as they
/// do together, and is told in the frame of the first one.
pub(crate) fn turn_of(flesh: &Field, anchors: &[Anchor]) -> Option<Quat> {
    let first = anchors.first()?;
    if let Some(plate) = flesh.plate(&first.bone) {
        return Some(plate.turn);
    }
    let turn = |bone: &TaperedCapsule| Seat::on(bone, 0.0).turn;
    let parts = anchors.iter().filter_map(|anchor| {
        let part = flesh.part(&anchor.bone)?;
        Some((part, anchor.weight))
    });
    let mut own = None;
    let mut sum = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    for (part, weight) in parts {
        let rest = *own.get_or_insert_with(|| turn(&part.rest));
        let turned = turn(&part.posed) * turn(&part.rest).inverse() * rest;
        // Both signs are the same turn.
        let sign = if sum.dot(turned) < 0.0 { -1.0 } else { 1.0 };
        sum += turned * (sign * weight);
    }
    let long = sum.length();
    (own.is_some() && long > 1e-6).then(|| sum / long)
}

pub(crate) fn place(flesh: &Field, anchors: &[Anchor]) -> Option<Vec3> {
    if let Some(Anchor { bone, coords, .. }) = anchors.first()
        && let Some(plate) = flesh.plate(bone)
    {
        // It may have been made thicker since.
        return Some(plate.settle(plate.outside(plate.held(*coords))));
    }
    // The average cuts the corner of a bent joint, so bring it back to the skin.
    place_freely(flesh, anchors).map(|p| flesh.lay_down(flesh.settle(p)))
}

/// The path of one scar in one pose.
#[derive(Default, Clone, Debug)]
pub struct Strand {
    points: Vec<ScarPoint>,
    on_plate: bool,
}

impl Strand {
    pub fn points(&self) -> &[ScarPoint] {
        &self.points
    }

    /// Whether it is cut into a plate and not into the skin.
    pub fn on_plate(&self) -> bool {
        self.on_plate
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScarPoint {
    pub position: Vec3,
    pub width: f32,
}

/// A run of links in [`ScarRelief::points`] with a sphere around all they touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScarChunk {
    pub center: Vec3,
    pub radius: f32,
    /// Index of the first point. The chunk ends at point `first + links`.
    pub first: u32,
    pub links: u32,
    /// Whether these are cut into a plate and not into the skin.
    pub on_plate: bool,
}

/// What a set of scars does to the surface in one pose.
///
/// Each scar is a swelling with a wound cut into it. Where links or whole scars
/// overlap, the highest swelling and the deepest wound win. That keeps lips from
/// filling in the wounds they cross, and any number of scars can pile up without
/// the surface becoming too steep to trace.
#[derive(Clone, Debug, Default)]
pub struct ScarRelief {
    points: Vec<ScarPoint>,
    chunks: Vec<ScarChunk>,
    slope: f32,
    max_relief: f32,
}

impl ScarRelief {
    pub fn new<'a>(strands: impl IntoIterator<Item = &'a Strand>) -> Self {
        let mut relief = Self::default();
        let mut widening = 0.0f32;
        for Strand {
            points: strand,
            on_plate,
        } in strands
        {
            if strand.len() < 2 {
                continue;
            }
            for link in strand.windows(2) {
                let run = link[0].position.distance(link[1].position);
                widening = widening.max((link[1].width - link[0].width).abs() / run);
            }
            let links = strand.len() - 1;
            for first in (0..links).step_by(CHUNK) {
                let count = CHUNK.min(links - first);
                let points = &strand[first..=first + count];
                let low = points.iter().fold(Vec3::INFINITY, |v, p| v.min(p.position));
                let high = points
                    .iter()
                    .fold(Vec3::NEG_INFINITY, |v, p| v.max(p.position));
                let center = (low + high) * 0.5;
                let radius = points
                    .iter()
                    .map(|p| p.position.distance(center) + p.width * REACH)
                    .fold(0.0, f32::max);
                relief.chunks.push(ScarChunk {
                    center,
                    radius,
                    first: (relief.points.len() + first) as u32,
                    links: count as u32,
                    on_plate: *on_plate,
                });
            }
            relief.points.extend(strand);
        }
        if !relief.chunks.is_empty() {
            relief.slope = steepest(swelling, widening) + steepest(wound, widening);
            let widest = relief.points.iter().map(|p| p.width).fold(0.0, f32::max);
            relief.max_relief = widest * LIP;
        }
        relief
    }

    pub fn points(&self) -> &[ScarPoint] {
        &self.points
    }

    pub fn chunks(&self) -> &[ScarChunk] {
        &self.chunks
    }
}

impl ScarRelief {
    /// The highest swelling and the deepest wound at `p`, of the scars in the skin or
    /// of those in plates.
    fn relief_on(&self, p: Vec3, plates: bool) -> [f32; 2] {
        let (mut raised, mut carved) = (0.0f32, 0.0f32);
        self.links_near(p, plates, |away, width| {
            raised = raised.max(width * swelling(away));
            carved = carved.max(width * wound(away));
        });
        [raised, carved]
    }

    /// How far each link near `p` is, relative to its width there, and that width.
    fn links_near(&self, p: Vec3, plates: bool, mut see: impl FnMut(f32, f32)) {
        let chunks = self.chunks.iter().filter(|chunk| chunk.on_plate == plates);
        for chunk in chunks {
            if p.distance(chunk.center) >= chunk.radius {
                continue;
            }
            let first = chunk.first as usize;
            for link in self.points[first..=first + chunk.links as usize].windows(2) {
                let [a, b] = [link[0], link[1]];
                let along = b.position - a.position;
                let from = p - a.position;
                let t = (from.dot(along) / along.length_squared()).clamp(0.0, 1.0);
                let width = a.width + (b.width - a.width) * t;
                let away = (from - along * t).length() / width;
                if away < REACH {
                    see(away, width);
                }
            }
        }
    }
}

impl ScarRelief {
    /// How much a point of the skin belongs to a scar: to its healed lips and to its open
    /// middle, each from 0 to 1.
    pub fn marks(&self, p: Vec3) -> [f32; 2] {
        let mut marks = [0.0f32; 2];
        self.links_near(p, false, |away, _| {
            marks[0] = marks[0].max(swelling(away) / LIP);
            marks[1] = marks[1].max(wound(away) / (LIP + DEPTH));
        });
        marks
    }
}

impl Detail for ScarRelief {
    fn relief(&self, p: Vec3) -> f32 {
        let [raised, carved] = self.relief_on(p, false);
        raised - carved
    }

    /// Plates do not swell. A gouge is all that is left of a scar there.
    fn plate_relief(&self, p: Vec3) -> f32 {
        let [_, carved] = self.relief_on(p, true);
        -GOUGE * carved
    }

    fn slope(&self) -> f32 {
        self.slope
    }

    fn max_relief(&self) -> f32 {
        self.max_relief
    }
}

/// Raised flesh of a scar of width 1, by distance from the center line.
fn swelling(away: f32) -> f32 {
    LIP * (-(away / 1.25).powi(6)).exp()
}

/// Cut through the swelling of a scar of width 1, by distance from the center
/// line. What it leaves standing are the lips.
fn wound(away: f32) -> f32 {
    (LIP + DEPTH) * (-(away / 0.5).powi(2)).exp()
}

/// The most that `width * profile(distance / width)` changes per unit travelled,
/// when the width itself changes by up to `widening`.
fn steepest(profile: fn(f32) -> f32, widening: f32) -> f32 {
    const STEPS: usize = 400;
    let h = REACH / STEPS as f32;
    (0..STEPS)
        .map(|i| {
            let away = (i as f32 + 0.5) * h;
            let slope = (profile(away + 0.5 * h) - profile(away - 0.5 * h)) / h;
            slope.abs() + (profile(away) - away * slope).abs() * widening
        })
        .fold(0.0, f32::max)
}
