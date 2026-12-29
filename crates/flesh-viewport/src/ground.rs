//! The grid under the creature, which shows where level is.

use flesh_kernel::{Field, Floor, Vec3};

/// About how many squares fit along the creature.
const ACROSS: f32 = 12.0;
/// How far under the creature it lies, relative to the creature's size.
const GAP: f32 = 0.002;

/// Where the grid lies and how big its squares are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub floor: Floor,
    /// The side of a square.
    pub square: f32,
    /// It fades out around here, by `reach` at the latest. This is how far along the floor from
    /// its own middle.
    pub middle: [f32; 2],
    pub reach: f32,
}

impl Ground {
    /// Right under the lowest point of a creature.
    pub fn under(flesh: &Field) -> Self {
        Self::on(floor_under(flesh), flesh)
    }

    /// On this floor, wherever the creature is.
    pub fn on(floor: Floor, flesh: &Field) -> Self {
        let (center, radius) = flesh.bounding_sphere();
        let size = 2.0 * radius.max(1e-3);
        Self {
            floor,
            square: rounded(size / ACROSS),
            middle: floor
                .along()
                .map(|along| along.dot(center - floor.middle())),
            reach: 2.5 * size,
        }
    }
}

/// A level floor right under the lowest point of a creature.
pub(crate) fn floor_under(flesh: &Field) -> Floor {
    let (_, radius) = flesh.bounding_sphere();
    Floor::level(lowest(flesh) - GAP * 2.0 * radius.max(1e-3))
}

/// The 1, 2 or 5 with zeros that is closest, so that the squares only change size when the
/// creature really does.
fn rounded(size: f32) -> f32 {
    let tens = 10.0_f32.powf(size.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0].map(|step| step * tens);
    let off = |step: &f32| (size / step).ln().abs();
    steps
        .into_iter()
        .min_by(|a, b| off(a).total_cmp(&off(b)))
        .unwrap_or(size)
}

/// How low the creature reaches.
fn lowest(flesh: &Field) -> f32 {
    -reach(flesh, -1.0)
}

/// How far the creature reaches up, with `way` at 1, or down, at -1. It looks at the skin from
/// beyond every end of a bone, and beyond the edges of plates.
pub(crate) fn reach(flesh: &Field, way: f32) -> f32 {
    let (center, radius) = flesh.bounding_sphere();
    let limit = way * center.y + radius;
    // Each with how far the skin could be there.
    let bones = flesh.parts().iter().flat_map(|part| {
        let bone = &part.posed;
        let (middle, reach) = bone.bounding_sphere();
        [bone.start(), bone.end(), middle].map(|at| (at, way * middle.y + reach))
    });
    let heads = flesh.heads().iter().flat_map(|head| {
        let place = head.posed;
        let along = [0.0, 0.25, 0.5, 0.75, 1.0].map(|z| place.outside(Vec3::Z * z));
        along.map(|at| (at, way * at.y + place.length))
    });
    let plates = flesh.plates().iter().flat_map(|plate| {
        let most = way * plate.center.y + plate.radius;
        let edge = plate.path.iter().map(|p| plate.outside(*p));
        edge.map(move |at| (at, most))
    });
    let mut spots: Vec<_> = bones.chain(heads).chain(plates).collect();
    spots.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut farthest = f32::NEG_INFINITY;
    for (at, most) in spots {
        if most <= farthest {
            break;
        }
        let from = Vec3::new(at.x, way * (limit + 0.01 * radius), at.z);
        if let Some(hit) = flesh.raycast(from, Vec3::NEG_Y * way) {
            farthest = farthest.max(way * hit.y);
        }
    }
    if farthest.is_finite() {
        farthest
    } else {
        limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Studio, clawed_arm};

    #[test]
    fn squares_come_in_round_sizes() {
        for (size, square) in [
            (0.13, 0.1),
            (0.17, 0.2),
            (0.9, 1.0),
            (3.9, 5.0),
            (0.021, 0.02),
        ] {
            assert!((rounded(size) / square - 1.0).abs() < 1e-4, "{size}");
        }
    }

    #[test]
    fn the_creature_stands_on_it() {
        let studio = Studio::new(clawed_arm());
        let flesh = studio.flesh();
        let ground = Ground::under(flesh);
        let (center, radius) = flesh.bounding_sphere();
        // Nothing sticks out below, and it is no further down than it has to be.
        let mut closest = f32::INFINITY;
        for x in -60..=60 {
            for z in -60..=60 {
                let off = Vec3::new(x as f32, 0.0, z as f32) * radius / 60.0;
                let at = Vec3::new(center.x, ground.floor.height, center.z) + off;
                closest = closest.min(flesh.distance(at).value);
            }
        }
        assert!(closest > 0.0, "it cuts into the creature by {closest}");
        assert!(closest < 0.05 * radius, "it is {closest} too low");
    }
}
