//! Where the light on the creature comes from.

use glam::{Mat3, Vec3};

use crate::OrbitCamera;

/// A lamp, and a pale sky all around that is brighter on one side. Both are unit vectors
/// toward where the light comes from.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Light {
    pub lamp: Vec3,
    pub sky: Vec3,
}

/// Over the left shoulder of someone who looks at the creature from the front.
impl Default for Light {
    fn default() -> Self {
        Self {
            lamp: Vec3::new(-0.42, 0.74, 0.52).normalize(),
            sky: Vec3::Y,
        }
    }
}

impl Light {
    /// Short of straight up or down, where it would no longer be clear which way is around.
    const MAX_PITCH: f32 = 1.5;

    /// The light that a camera carries along. In the first view of a creature, it is the same
    /// as the default.
    pub fn following(camera: &OrbitCamera) -> Self {
        let first = OrbitCamera::framing((Vec3::ZERO, 1.0));
        let axes = |camera: &OrbitCamera| Mat3::from_cols_array_2d(&camera.axes().map(Vec3::into));
        let turn = axes(camera) * axes(&first).transpose();
        let light = Self::default();
        Self {
            lamp: (turn * light.lamp).normalize(),
            sky: (turn * light.sky).normalize(),
        }
    }

    /// The same with the lamp swung around the creature and up, in radians.
    #[must_use]
    pub fn swung(&self, around: f32, up: f32) -> Self {
        let yaw = self.lamp.x.atan2(self.lamp.z) + around;
        let pitch = self.lamp.y.clamp(-1.0, 1.0).asin();
        // It may be beyond that already, and must not jump.
        let most = Self::MAX_PITCH.max(pitch.abs());
        let pitch = (pitch + up).clamp(-most, most);
        let level = pitch.cos();
        let lamp = Vec3::new(yaw.sin() * level, pitch.sin(), yaw.cos() * level);
        Self { lamp, ..*self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(yaw: f32, pitch: f32) -> OrbitCamera {
        OrbitCamera {
            yaw,
            pitch,
            ..OrbitCamera::framing((Vec3::ZERO, 1.0))
        }
    }

    #[test]
    fn it_looks_the_same_from_every_side() {
        let first = camera(0.35, 0.25);
        let seen = |light: Light, camera: &OrbitCamera| {
            let axes = camera.axes();
            [light.lamp, light.sky].map(|way| Vec3::from(axes.map(|axis| way.dot(axis))))
        };
        let expected = seen(Light::default(), &first);
        for (yaw, pitch) in [(0.35, 0.25), (3.0, 0.0), (-1.2, -1.5), (0.4, 1.5)] {
            let camera = camera(yaw, pitch);
            let light = seen(Light::following(&camera), &camera);
            assert!(light[0].distance(expected[0]) < 1e-5);
            assert!(light[1].distance(expected[1]) < 1e-5);
        }
    }

    #[test]
    fn it_swings_with_the_hand_and_never_flips() {
        let light = Light::default();
        assert!(light.swung(0.0, 0.0).lamp.distance(light.lamp) < 1e-5);
        // Seen from the front, right is +X.
        assert!(light.swung(0.3, 0.0).lamp.x > light.lamp.x);
        assert!(light.swung(0.0, 0.3).lamp.y > light.lamp.y);
        let high = light.swung(0.0, 9.0).lamp;
        assert!(high.y < 1.0 && high.z > 0.0 && high.x < 0.0);
    }
}
