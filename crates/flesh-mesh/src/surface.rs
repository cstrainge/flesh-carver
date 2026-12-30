use flesh_kernel::{Field, PosedEye, PosedHead, PosedPlate, Vec3, WebPanel};

use crate::quick::Quick;

/// What is turned into a mesh.
#[derive(Clone, Copy)]
pub struct Surface<'a> {
    of: Of<'a>,
    /// Bones are at least this thick.
    least: f32,
    /// How much thicker everything is.
    swell: f32,
    middle: Option<f32>,
    /// The same creature without eyes and mouths, if it has any.
    smooth: Option<&'a Field>,
    /// The same creature with its mouths, if they are full here.
    hollow: Option<&'a Field>,
    /// What was measured before, if it does not have to be exact.
    quick: Option<&'a Quick>,
}

#[derive(Clone, Copy)]
enum Of<'a> {
    Skin(&'a Field),
    /// One of the plates of a creature, by its place among them.
    Plate(&'a Field, usize),
}

/// Half of how thick skin between limbs is, relative to those, when it is more like flesh.
const FLESHY: f32 = 0.55;
/// How many steps, of a quarter of how thick thin skin is, to look for its other side.
const FACING: usize = 12;
/// How far apart places are where distances are measured, relative to the creature, if that
/// has to be quick.
const QUICK: f32 = 1.2e-3;
/// The same is relative to a head this far around its middle, relative to its length.
const AROUND_HEAD: f32 = 0.9;
/// How far the two sides of a mirrored creature may differ, relative to its size.
const LOPSIDED: f32 = 1.5e-3;

impl<'a> Surface<'a> {
    /// The skin of a creature, without its plates and scars.
    pub fn skin(field: &'a Field) -> Self {
        Self::new(Of::Skin(field), field.parts()[0].posed.start().x)
    }

    /// One of the [plates](Field::plates) of a creature, with what was sculpted on it.
    pub fn plate(field: &'a Field, index: usize) -> Self {
        Self::new(Of::Plate(field, index), field.parts()[0].posed.start().x)
    }

    fn new(of: Of<'a>, middle: f32) -> Self {
        let mut surface = Self {
            of,
            least: 0.0,
            swell: 0.0,
            middle: None,
            smooth: None,
            hollow: None,
            quick: None,
        };
        if surface.is_mirrored(middle) {
            surface.middle = Some(middle);
        }
        surface
    }

    /// The creature as if it had no eyes and no mouths, if it has any.
    pub(crate) fn without_openings(self) -> Option<Field> {
        let has_mouths = self.heads().iter().any(|head| head.mouth.is_some());
        let field = self
            .field()
            .filter(|_| has_mouths || !self.eyes().is_empty());
        field.map(Field::without_openings)
    }

    /// The creature with flesh in its mouths.
    pub(crate) fn with_full_mouths(self) -> Field {
        let field = self.field().expect("only skin has mouths");
        field.with_full_mouths()
    }

    /// That one, which knows where the mouths were. The outside of thin lips is easily
    /// mistaken for the inside without it.
    pub(crate) fn full(self, full: &'a Field) -> Self {
        let hollow = self.field();
        Self {
            hollow,
            ..self.on(full)
        }
    }

    /// The same with the mouths it had.
    pub(crate) fn hollow(self) -> Self {
        self.hollow.map_or(self, |field| self.on(field))
    }

    pub(crate) fn without_eyes(self) -> Field {
        let field = self.field().expect("only skin has eyes");
        field.without_eyes()
    }

    /// Whether there are mouths that are filled with flesh.
    pub(crate) fn is_filled(self) -> bool {
        self.heads().iter().any(PosedHead::is_filled)
    }

    /// The same with that to compare with.
    pub(crate) fn beside(self, smooth: &'a Field) -> Self {
        let smooth = Some(smooth);
        Self { smooth, ..self }
    }

    /// The skin of another creature with the same sides.
    pub(crate) fn on(self, field: &'a Field) -> Self {
        let of = Of::Skin(field);
        Self {
            of,
            quick: None,
            ..self
        }
    }

    /// The skin without eyes and mouths.
    pub(crate) fn smooth(self) -> Self {
        match self.smooth {
            Some(field) => Self {
                of: Of::Skin(field),
                smooth: None,
                hollow: None,
                quick: None,
                ..self
            },
            None => self,
        }
    }

    pub(crate) fn field(self) -> Option<&'a Field> {
        match self.of {
            Of::Skin(field) => Some(field),
            Of::Plate(..) => None,
        }
    }

    /// The thin skin between limbs. A fleshy palm is a part of the body like any other, and
    /// so is a web that lies in the flesh and only lifts the skin a little. A sheet of its own
    /// would show through the skin in shreds.
    pub(crate) fn webs(self) -> Vec<&'a WebPanel> {
        let Some(field) = self.field() else {
            return Vec::new();
        };
        let is_fleshy = |web: &WebPanel| {
            let limbs = web.bones[..2].iter().map(|bone| {
                let [a, b] = field.parts()[*bone].posed.radii();
                a.max(b)
            });
            let limb = limbs.fold(0.0, f32::max);
            web.panel.thick[0].max(web.panel.thick[1]) > FLESHY * limb
        };
        if field.webs().is_empty() {
            return Vec::new();
        }
        let plain = field.without_webs(|_| true);
        let plain = Surface::skin(&plain);
        let stands_out = |web: &WebPanel| {
            const STEPS: usize = 8;
            let mut spots = (0..=STEPS * STEPS + 2 * STEPS).map(|i| {
                let [u, v] = [i % (STEPS + 1), i / (STEPS + 1)].map(|k| k as f32 / STEPS as f32);
                let [near, far] = web.panel.thick;
                (web.panel.point(u, v), near + (far - near) * v)
            });
            spots.any(|(p, thick)| plain.distance(p) > thick)
        };
        // All panels of a web go together.
        let of = |fits: &dyn Fn(&WebPanel) -> bool| -> Vec<_> {
            let webs = field.webs().iter().filter(|web| fits(web));
            webs.map(|web| &web.web).collect()
        };
        let [fleshy, standing] = [of(&is_fleshy), of(&stands_out)];
        let webs = field.webs().iter();
        webs.filter(|web| !fleshy.contains(&&web.web) && standing.contains(&&web.web))
            .collect()
    }

    /// The creature without that, if it has any.
    pub(crate) fn without_webs(self) -> Option<Field> {
        let webs = self.webs();
        let field = self.field().filter(|_| !webs.is_empty());
        field.map(|field| field.without_webs(|web| webs.iter().any(|gone| gone.web == web.web)))
    }

    pub(crate) fn heads(self) -> &'a [PosedHead] {
        self.field().map_or(&[], Field::heads)
    }

    pub(crate) fn eyes(self) -> &'a [PosedEye] {
        self.field().map_or(&[], Field::eyes)
    }

    /// Whether both sides of a plane across x are the same.
    fn is_mirrored(self, middle: f32) -> bool {
        let (center, size) = self.bounds();
        let far = LOPSIDED * size;
        if (center.x - middle).abs() > far {
            return false;
        }
        let around = |(p, r): (Vec3, f32)| {
            let ways = [
                Vec3::X,
                -Vec3::X,
                Vec3::Y,
                -Vec3::Y,
                Vec3::Z,
                -Vec3::Z,
                Vec3::ONE.normalize(),
                -Vec3::ONE.normalize(),
            ];
            ways.map(|way| p + way * r)
        };
        let mut places = self.places();
        places.extend([0.25, 0.5, 0.75, 1.0].map(|part| (center, part * size)));
        places.into_iter().flat_map(around).all(|p| {
            let twin = Vec3::new(2.0 * middle - p.x, p.y, p.z);
            (self.distance(p) - self.distance(twin)).abs() < far
        })
    }

    /// Where the middle of the creature is along x, if this is the same on both sides.
    pub(crate) fn middle(self) -> Option<f32> {
        self.middle
    }

    /// Somewhere to keep distances for [`quickly`](Self::quickly).
    pub(crate) fn notes(self) -> Quick {
        let quick = Quick::new(QUICK * self.bounds().1);
        // The lids and lips of a small head are finer than that.
        self.heads().iter().fold(quick, |quick, head| {
            let (head, long) = (&head.posed, head.posed.length);
            let middle = head.outside(Vec3::Z * 0.5);
            quick.finer(middle, AROUND_HEAD * long, QUICK * long)
        })
    }

    /// The same, but roughly. Every place is only measured once.
    pub(crate) fn quickly(self, quick: &'a Quick) -> Self {
        let quick = Some(quick);
        Self { quick, ..self }
    }

    /// The same with bones thinner than this made thicker, so that a coarse look cannot
    /// miss them.
    pub(crate) fn thickened(self, least: f32) -> Self {
        Self { least, ..self }
    }

    /// The same with everything this much thicker, which closes small gaps.
    pub(crate) fn swollen(self, swell: f32) -> Self {
        Self { swell, ..self }
    }

    /// How far an edge goes through the air instead of along the skin, or less than 0 if it
    /// does not. Edges between two fingers do, when they are too far out.
    pub(crate) fn air_between(self, p: Vec3, q: Vec3) -> f32 {
        const LEAST: f32 = 0.1;
        self.distance(0.5 * (p + q)) - LEAST * p.distance(q)
    }

    pub fn distance(self, p: Vec3) -> f32 {
        let away = self.own_distance(p) - self.swell;
        if self.least == 0.0 {
            return away;
        }
        let thin = self.parts().iter().filter(|part| {
            let [a, b] = part.posed.radii();
            !part.is_muscle && a.min(b) < self.least
        });
        thin.fold(away, |away, part| {
            let bone = &part.posed;
            let [a, b] = bone.radii();
            let line = bone.line();
            let count = if line.is_straight() {
                1
            } else {
                line.pieces().count()
            };
            let pieces = line.pieces().enumerate();
            pieces.fold(away, |away, (i, [start, end])| {
                let way = end - start;
                let t = (p - start).dot(way) / way.length_squared().max(1e-12);
                let t = t.clamp(0.0, 1.0);
                if a + (b - a) * ((i as f32 + t) / count as f32) < self.least {
                    away.min(p.distance(start + way * t) - self.least)
                } else {
                    away
                }
            })
        })
    }

    fn own_distance(self, p: Vec3) -> f32 {
        let measure = |p| match self.of {
            Of::Skin(field) => field.whole_skin(p),
            Of::Plate(field, index) => field.plate_distance(index, p),
        };
        match self.quick {
            Some(quick) => quick.distance(p, measure),
            None => measure(p),
        }
    }

    /// The bones, if it is the skin.
    pub(crate) fn parts(self) -> &'a [flesh_kernel::Part] {
        match self.of {
            Of::Skin(field) => field.parts(),
            Of::Plate(..) => &[],
        }
    }

    pub(crate) fn as_plate(self) -> Option<&'a PosedPlate> {
        match self.of {
            Of::Skin(_) => None,
            Of::Plate(field, index) => Some(&field.plates()[index]),
        }
    }

    /// The most that the clay on a plate stands out, or `None` if nothing was sculpted on it.
    pub(crate) fn relief(self) -> Option<f32> {
        match self.of {
            Of::Skin(_) => None,
            Of::Plate(field, index) => field.shells()[index].as_ref().map(|clay| clay.high()),
        }
    }

    /// Points in the middle of it, with how thick it is there.
    pub(crate) fn places(self) -> Vec<(Vec3, f32)> {
        match self.of {
            Of::Skin(field) => {
                let bones = field.parts().iter().filter(|part| !part.is_muscle);
                let ends = bones.flat_map(|part| {
                    let [a, b] = part.posed.radii();
                    [(part.posed.start(), a), (part.posed.end(), b)]
                });
                ends.collect()
            }
            Of::Plate(field, index) => {
                let plate = &field.plates()[index];
                let p = self.settle(plate.origin);
                let out = self.gradient(p).normalize_or_zero();
                vec![(p - out * (0.4 * plate.thickness), plate.thickness)]
            }
        }
    }

    /// The radius of the thinnest bone, leaving out the points of claws.
    pub(crate) fn thinnest(self) -> f32 {
        let field = match self.of {
            Of::Skin(field) => field,
            Of::Plate(field, index) => return field.plates()[index].thickness,
        };
        let bones = field.parts().iter().filter(|part| !part.is_muscle);
        let radii = bones.map(|part| {
            let [a, b] = part.posed.radii();
            a.max(b)
        });
        radii.fold(f32::INFINITY, f32::min)
    }

    /// A sphere around it.
    pub(crate) fn bounds(self) -> (Vec3, f32) {
        match self.of {
            Of::Skin(field) => field.bounding_sphere(),
            Of::Plate(field, index) => {
                let plate = &field.plates()[index];
                let high = self.relief().unwrap_or(0.0);
                (plate.center, plate.radius + plate.thickness + high)
            }
        }
    }

    pub(crate) fn gradient(self, p: Vec3) -> Vec3 {
        const H: f32 = 4e-4;
        let h = self.quick.map_or(H, |quick| 0.5 * quick.cell(p));
        // Four corners of a cube say as much as six points along the axes.
        let corners = [
            Vec3::new(1.0, -1.0, -1.0),
            Vec3::new(-1.0, -1.0, 1.0),
            Vec3::new(-1.0, 1.0, -1.0),
            Vec3::new(1.0, 1.0, 1.0),
        ];
        let slope: Vec3 = corners
            .iter()
            .map(|corner| *corner * self.distance(p + *corner * h))
            .sum();
        slope / (4.0 * h)
    }

    /// Moves a point that is near the surface onto it.
    pub fn settle(self, p: Vec3) -> Vec3 {
        self.settle_within(p, 1e-5)
    }

    /// Moves a point of a coarse mesh onto the surface. `out` is which way that mesh faces
    /// there. Where limbs overlap a lot, a point deep inside finds no way out by itself, or
    /// comes out on the wrong side. Goes no further than `far`.
    pub(crate) fn surfaced(self, p: Vec3, out: Vec3, far: f32) -> Vec3 {
        const STEPS: usize = 24;
        const HALVINGS: usize = 12;
        let close = 1e-4 * self.bounds().1;
        let on = self.settle(p);
        let way = on - p;
        let is_near = way.dot(out) >= 0.5 * way.length() && way.length() < far;
        if self.distance(p) >= 0.0 || (is_near && self.distance(on).abs() < close) {
            return on;
        }
        let step = far / STEPS as f32;
        let Some(mut to) = (1..=STEPS)
            .map(|i| i as f32 * step)
            .find(|t| self.distance(p + out * *t) >= 0.0)
        else {
            return on;
        };
        let mut from = to - step;
        for _ in 0..HALVINGS {
            let half = 0.5 * (from + to);
            if self.distance(p + out * half) >= 0.0 {
                to = half;
            } else {
                from = half;
            }
        }
        p + out * to
    }

    /// The same as [`settle`](Self::settle), but on the side of `thin` skin that faces `out`.
    /// Stays put if that is not near.
    pub(crate) fn settle_facing(self, p: Vec3, out: Vec3, thin: f32) -> Vec3 {
        let mut q = p;
        for _ in 0..FACING {
            let slope = self.gradient(q);
            if slope.dot(out) >= 0.0 {
                let on = self.settle(q);
                if self.gradient(on).dot(out) >= 0.0 {
                    return on;
                }
            }
            q += out * (0.5 * thin);
        }
        p
    }

    /// The same, but no closer than it has to be.
    pub(crate) fn settle_within(self, mut p: Vec3, close: f32) -> Vec3 {
        for _ in 0..12 {
            let value = self.distance(p);
            if value.abs() < close {
                break;
            }
            let slope = self.gradient(p);
            p -= slope * (value / slope.length_squared().max(0.25));
        }
        p
    }
}
