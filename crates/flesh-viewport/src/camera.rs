use glam::Vec3;

/// A camera that circles a target. Angles are in radians.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OrbitCamera {
    pub target: Vec3,
    /// Zero looks along -Z. Positive moves the camera towards +X.
    pub yaw: f32,
    /// Positive looks down from above.
    pub pitch: f32,
    pub distance: f32,
}

impl OrbitCamera {
    /// Tangent of half the vertical field of view, about 35 degrees in all.
    pub const HALF_HEIGHT: f32 = 0.315;
    /// About 86 degrees. Short of straight up or down, so that left and right stay clear.
    pub const MAX_PITCH: f32 = 1.5;

    /// Frames a creature from slightly above, given its bounding sphere. Sits a
    /// little inside the full fit, since creatures rarely fill their sphere.
    pub fn framing((center, radius): (Vec3, f32)) -> Self {
        Self {
            target: center,
            yaw: 0.35,
            pitch: 0.25,
            distance: 0.85 * radius / Self::HALF_HEIGHT,
        }
    }

    /// Unit vectors to the right, up and forward.
    pub fn axes(&self) -> [Vec3; 3] {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        let forward = -Vec3::new(sin_yaw * cos_pitch, sin_pitch, cos_yaw * cos_pitch);
        let right = Vec3::new(cos_yaw, 0.0, -sin_yaw);
        [right, right.cross(forward), forward]
    }

    pub fn eye(&self) -> Vec3 {
        let [_, _, forward] = self.axes();
        self.target - forward * self.distance
    }

    /// Unit direction through a point of the image, in window heights right and up
    /// from its middle.
    pub fn ray(&self, x: f32, y: f32) -> Vec3 {
        let [right, up, forward] = self.axes();
        (forward + (right * x + up * y) * 2.0 * Self::HALF_HEIGHT).normalize()
    }

    /// Where a point in front of the camera shows up in the image. The inverse of
    /// [`ray`](Self::ray).
    pub fn locate(&self, p: Vec3) -> [f32; 2] {
        let [right, up, forward] = self.axes();
        let from_eye = p - self.eye();
        let height = 2.0 * Self::HALF_HEIGHT * from_eye.dot(forward);
        [from_eye.dot(right) / height, from_eye.dot(up) / height]
    }

    /// The same view from other angles, with `around` where it was in the image.
    #[must_use]
    pub fn turned(&self, yaw: f32, pitch: f32, around: Vec3) -> Self {
        let from_eye = around - self.eye();
        let place = self.axes().map(|axis| from_eye.dot(axis));
        let mut turned = Self {
            yaw,
            pitch: pitch.clamp(-Self::MAX_PITCH, Self::MAX_PITCH),
            ..*self
        };
        let [right, up, forward] = turned.axes();
        let eye = around - right * place[0] - up * place[1] - forward * place[2];
        turned.target = eye + forward * self.distance;
        turned
    }

    /// Moves the target so that it follows the cursor.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let [right, up, _] = self.axes();
        let height = 2.0 * Self::HALF_HEIGHT * self.distance;
        self.target += (up * dy - right * dx) * height;
    }

    /// Positive amounts move closer.
    pub fn zoom(&mut self, amount: f32) {
        self.zoom_to(amount, self.target);
    }

    /// The same, with `point` where it was in the image. It comes closer, and what is
    /// around it makes room.
    pub fn zoom_to(&mut self, amount: f32, point: Vec3) {
        let distance = (self.distance * (-amount).exp()).clamp(0.02, 100.0);
        self.target = point + (self.target - point) * (distance / self.distance);
        self.distance = distance;
    }

    /// Looks at what is as far away as `point`, without a change to the image. How far a drag
    /// slides the view goes by that.
    pub fn focus(&mut self, point: Vec3) {
        let (eye, forward) = (self.eye(), self.axes()[2]);
        self.distance = (point - eye).dot(forward).clamp(0.02, 100.0);
        self.target = eye + forward * self.distance;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> OrbitCamera {
        OrbitCamera {
            target: Vec3::new(1.0, 2.0, 3.0),
            yaw: 0.0,
            pitch: 0.0,
            distance: 5.0,
        }
    }

    #[test]
    fn starts_in_front_of_the_target() {
        assert!(camera().eye().distance(Vec3::new(1.0, 2.0, 8.0)) < 1e-5);
        let [right, up, forward] = camera().axes();
        assert!(right.distance(Vec3::X) + up.distance(Vec3::Y) < 1e-5);
        assert!(forward.distance(-Vec3::Z) < 1e-5);
    }

    #[test]
    fn turning_keeps_distance_and_never_flips() {
        let mut camera = camera();
        for _ in 0..50 {
            camera = camera.turned(camera.yaw - 0.5, camera.pitch + 0.8, camera.target);
            assert!((camera.eye().distance(camera.target) - 5.0).abs() < 1e-4);
            assert!(camera.axes()[1].y > 0.0);
        }
        assert!(camera.eye().y > camera.target.y);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let camera = camera();
        let ray = camera.ray(0.3, -0.2);
        let aside = camera.eye() + ray * (camera.distance / ray.dot(camera.axes()[2]));
        assert!((aside.z - camera.target.z).abs() < 1e-4);
        for point in [aside, Vec3::new(1.4, 1.7, 4.0)] {
            let was = camera.locate(point);
            for amount in [0.7, -0.7, 20.0] {
                let mut camera = camera;
                camera.zoom_to(amount, point);
                let now = camera.locate(point);
                assert!((was[0] - now[0]).abs() + (was[1] - now[1]).abs() < 1e-3);
                assert_eq!(camera.eye().distance(point) < 5.0, amount > 0.0);
            }
        }
    }

    #[test]
    fn dragging_right_pans_the_scene_right() {
        let mut camera = camera();
        camera.pan(0.5, 0.0);
        assert!(camera.target.x < 1.0);
    }
}
