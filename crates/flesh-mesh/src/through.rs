//! How light gets through a body, going by what is under the skin.
//!
//! An ear in front of a lamp is red, and a skull is not. So light is followed from the skin
//! inward, and each layer takes its own share of every color out of it. Lengths are those of a
//! grown man, and go with the size of the creature: a giant's ears glow like a man's.

use flesh_kernel::{Field, TaperedCapsule, Vec3};

/// The part of a creature's size (see [`Field::bounding_sphere`]) that is a millimeter on a man.
const MILLIMETER: f32 = 1.0 / 900.0;
/// What a millimeter of each takes away from red, green and blue light. These are rough numbers
/// in the order that measured tissue has: blood lets little but red through.
const FLESH: Vec3 = Vec3::new(0.12, 0.55, 0.75);
const MUSCLE: Vec3 = Vec3::new(0.3, 1.5, 1.7);
const BONE: Vec3 = Vec3::new(0.7, 0.85, 1.0);
/// How dense muscle is, if bone is 1 and other flesh 0.
const MEAT: f32 = 0.35;
/// Light that goes in spreads about this far, in millimeters, before it comes out again.
const SPREAD: f32 = 8.0;
/// How deep below the mesh the skin can be, in millimeters.
const DEEPEST: f32 = 6.0;
/// How far the ways that are not straight in lean, as a tangent, and their part.
const LEAN: f32 = 0.6;
const LEANING: f32 = 0.15;

/// What light meets under a point of the skin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Through {
    /// How much light of each color comes out here from behind.
    pub color: Vec3,
    /// How dense it is close below, from 0 for soft flesh to 1 for bone.
    pub dense: f32,
}

/// The layers under a skin.
pub(crate) struct Layers<'a> {
    pub field: &'a Field,
    /// Every muscle, with a ball around it.
    pub muscles: &'a [(Vec3, f32, &'a TaperedCapsule)],
    pub size: f32,
}

impl Layers<'_> {
    /// What is below a point where the skin faces `out`.
    pub fn below(&self, p: Vec3, out: Vec3) -> Through {
        let side = out.any_orthonormal_vector();
        let front = out.cross(side);
        let straight = self.along(p, -out);
        let mut color = straight.color * (1.0 - 4.0 * LEANING);
        let mut dense = straight.dense * (1.0 - 4.0 * LEANING);
        for aside in [side, -side, front, -front] {
            let way = self.along(p, (aside * LEAN - out).normalize());
            color += way.color * LEANING;
            dense += way.dense * LEANING;
        }
        Through { color, dense }
    }

    fn along(&self, p: Vec3, way: Vec3) -> Through {
        let unit = MILLIMETER * self.size;
        // In millimeters from here on.
        let (mut t, mut taken) = (0.0f32, Vec3::ZERO);
        let (mut dense, mut all) = (0.0, 0.0);
        let mut step = 0.3f32;
        // The mesh may lie a little above the real skin, as in a tight fold.
        let depth = |t: f32| -self.field.whole_skin(p + way * (t * unit)) / unit;
        let mut start = 0.0f32;
        while start < DEEPEST && depth(start + step) <= 0.0 {
            start += step;
        }
        if start >= DEEPEST {
            return Through::default();
        }
        // No light is left after this many.
        for _ in 0..40 {
            let q = p + way * ((start + t + 0.5 * step) * unit);
            let [muscle, hard] = self.at(q, unit);
            let flesh = FLESH.lerp(MUSCLE, muscle).lerp(BONE, hard);
            taken += flesh * step;
            // What the skin sees of it is less the deeper it is.
            let seen = (-t / SPREAD).exp() - (-(t + step) / SPREAD).exp();
            dense += (hard + MEAT * muscle * (1.0 - hard)) * seen;
            all += seen;
            t += step;
            if taken.x > 5.0 {
                return Through {
                    color: Vec3::ZERO,
                    dense: dense / all,
                };
            }
            let inside = depth(start + t);
            if inside <= 0.0 {
                // It is out, and went too far by as much.
                taken += flesh * inside.max(-step);
                break;
            }
            // Not past the other side, nor past a thin layer close to the skin.
            step = inside.clamp(0.3, 0.8 + 0.25 * t);
        }
        Through {
            color: (-taken.max(Vec3::ZERO)).exp(),
            dense: dense / all,
        }
    }

    /// How much of what is at a place is muscle, and how much is bone or the like. Layers blend
    /// over a millimeter.
    fn at(&self, q: Vec3, unit: f32) -> [f32; 2] {
        let part = |distance: f32| (0.5 - distance / unit).clamp(0.0, 1.0);
        let muscles = self.muscles.iter();
        let muscles = muscles.filter(|(center, reach, _)| q.distance(*center) < *reach);
        let muscle = muscles.map(|(.., posed)| part(posed.distance(q).value));
        let plates = self.field.plates().iter();
        let plates =
            plates.filter(|plate| q.distance(plate.center) < plate.radius + plate.thickness + unit);
        let hard = plates.map(|plate| part(plate.distance(q)));
        [muscle.fold(0.0, f32::max), hard.fold(0.0, f32::max)]
    }
}
