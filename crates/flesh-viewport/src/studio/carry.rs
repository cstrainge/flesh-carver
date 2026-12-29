use flesh_kernel::{Field, Vec3};

use super::select::{height_at, length, minus, plus};
use crate::OrbitCamera;

/// The longest and the shortest steps that it takes, in window heights.
const STRIDE: f32 = 0.04;
const SHORTEST: f32 = 0.005;
const STEPS: usize = 48;

/// A place on the skin that a hand moves.
///
/// It goes as far as the hand does and stays on the skin that it is on. Where that ends it
/// stops at the edge, and never jumps to what is behind it, in front of it or beside it.
pub(super) struct Carry {
    at: Vec3,
    /// From the pointer to it.
    hold: [f32; 2],
    /// Whether it could be seen when it was taken hold of.
    is_seen: bool,
}

impl Carry {
    /// Takes hold of a place on the skin of `flesh`, with the pointer near it.
    pub(super) fn new(flesh: &Field, camera: &OrbitCamera, at: Vec3, pointer: [f32; 2]) -> Self {
        Self {
            at,
            hold: minus(camera.locate(at), pointer),
            is_seen: is_seen(flesh, camera, at),
        }
    }

    /// Where it is with the pointer at `to`. If it `leaps`, that is right under the
    /// pointer, whatever is there.
    pub(super) fn to(
        &mut self,
        flesh: &Field,
        camera: &OrbitCamera,
        to: [f32; 2],
        leaps: bool,
    ) -> Vec3 {
        let goal = plus(to, self.hold);
        if leaps {
            if let Some(hit) = flesh.raycast(camera.eye(), camera.ray(to[0], to[1])) {
                (self.at, self.is_seen) = (hit, true);
            }
            return self.at;
        }
        let mut stride = STRIDE;
        for _ in 0..STEPS {
            let here = camera.locate(self.at);
            let left = length(minus(goal, here));
            if left < 1e-4 {
                break;
            }
            let part = (stride / left).min(1.0);
            let next = [0, 1].map(|k| here[k] + (goal[k] - here[k]) * part);
            let far = left * part * height_at(camera, self.at);
            if let Some(at) = self.over(flesh, camera, next, far, stride) {
                self.at = at;
                stride = (2.0 * stride).min(STRIDE);
            } else if stride > SHORTEST {
                stride = (0.5 * stride).max(SHORTEST);
            } else if let Some(at) = self.along_edge(flesh, camera, next, goal, left) {
                self.at = at;
            } else {
                break;
            }
        }
        self.at
    }

    /// The skin at a point of the image, if it is the same skin, `far` meters across the
    /// view from here.
    fn over(
        &self,
        flesh: &Field,
        camera: &OrbitCamera,
        next: [f32; 2],
        far: f32,
        stride: f32,
    ) -> Option<Vec3> {
        if !self.is_seen {
            return None;
        }
        let hit = flesh.raycast(camera.eye(), camera.ray(next[0], next[1]))?;
        let hop = hit.distance(self.at);
        // Skin that is seen from the side goes deep in a short step.
        let is_short = stride <= SHORTEST;
        let (steep, hollow) = if is_short { (8.0, 0.4) } else { (2.5, 0.2) };
        let least = if is_short {
            SHORTEST * height_at(camera, self.at)
        } else {
            0.0
        };
        let is_near = hop < steep * far.max(least);
        // Between two parts there is air.
        let is_one = || {
            [0.25, 0.5, 0.75].into_iter().all(|t| {
                let off = flesh.distance(self.at.lerp(hit, t)).value;
                off.abs() < hollow * hop + 1e-4
            })
        };
        (is_near && is_one()).then_some(hit)
    }

    /// The skin next to here on the way to `next`, where the image has something else.
    fn along_edge(
        &self,
        flesh: &Field,
        camera: &OrbitCamera,
        next: [f32; 2],
        goal: [f32; 2],
        left: f32,
    ) -> Option<Vec3> {
        let here = camera.locate(self.at);
        let by = minus(next, here);
        let [right, up, _] = camera.axes();
        let way = (right * by[0] + up * by[1]) * height_at(camera, self.at);
        let at = flesh.settle(self.at + way);
        let is_closer = length(minus(goal, camera.locate(at))) < left - 0.05 * length(by);
        let is_near = at.distance(self.at) < 2.0 * way.length();
        let is_fine = !self.is_seen || is_seen(flesh, camera, at);
        (is_closer && is_near && is_fine).then_some(at)
    }
}

/// Whether nothing is in front of a place on the skin.
fn is_seen(flesh: &Field, camera: &OrbitCamera, at: Vec3) -> bool {
    let [x, y] = camera.locate(at);
    let near = 0.02 * height_at(camera, at);
    let eye = camera.eye();
    let hit = flesh.raycast(eye, camera.ray(x, y));
    hit.is_none_or(|hit| eye.distance(hit) > eye.distance(at) - near)
}
