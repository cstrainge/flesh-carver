//! What a creature stands on.

use crate::Vec3;

/// A flat floor that stays where it is, whatever the creature does.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Floor {
    /// How high it is where x and z are 0, in meters.
    pub height: f32,
    /// How much it climbs toward the front and toward the left of the creature, which are +z
    /// and +x, in radians.
    pub tilt: [f32; 2],
}

impl Floor {
    /// The most that it tilts either way, in radians.
    pub const STEEPEST: f32 = 60.0 * std::f32::consts::PI / 180.0;

    /// A level one.
    pub fn level(height: f32) -> Self {
        Self {
            height,
            tilt: [0.0; 2],
        }
    }

    /// The point that it tilts around.
    pub fn middle(&self) -> Vec3 {
        Vec3::Y * self.height
    }

    /// The way that is straight away from it, on the side of the creature.
    pub fn up(&self) -> Vec3 {
        let [front, side] = self.tilt.map(f32::tan);
        Vec3::new(-side, 1.0, -front).normalize()
    }

    /// Two ways along it, square to each other. Those are x and z where it is level.
    pub fn along(&self) -> [Vec3; 2] {
        let up = self.up();
        let x = Vec3::new(up.y, -up.x, 0.0).normalize();
        [x, x.cross(up)]
    }

    /// How far a point is above it, or below if that is negative.
    pub fn above(&self, p: Vec3) -> f32 {
        (p - self.middle()).dot(self.up())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_climbs_the_way_it_is_told() {
        let level = Floor::level(0.5);
        assert_eq!(level.along(), [Vec3::X, Vec3::Z]);
        assert!((level.above(Vec3::new(3.0, 0.7, -2.0)) - 0.2).abs() < 1e-6);
        for (tilt, way) in [([0.3, 0.0], Vec3::Z), ([0.0, 0.3], Vec3::X)] {
            let floor = Floor { height: 0.5, tilt };
            let there = floor.middle() + way + Vec3::Y * 0.3_f32.tan();
            assert!(floor.above(there).abs() < 1e-6);
            let [x, z] = floor.along();
            for along in [x, z] {
                assert!(floor.above(floor.middle() + along).abs() < 1e-6);
            }
            assert!(x.dot(z).abs() < 1e-6);
        }
    }
}
