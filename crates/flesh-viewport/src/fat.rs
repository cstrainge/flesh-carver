//! Making the whole creature bonier or plumper.

use flesh_creature::SaveError;
use flesh_kernel::{Armature, Vec3};

use crate::{OrbitCamera, Studio, Tool, muscles::away_from};

/// This close to the middle counts as the middle, so that it is easy to find again.
const MIDDLE: f32 = 0.04;
/// The least that a drag goes by, relative to the whole creature. On a finger the
/// lightest touch would do everything otherwise.
const REACH: f32 = 0.15;

/// Flesh in the hand.
pub(crate) struct Kneading {
    /// The bone under it, and the way the camera faced.
    bone: [Vec3; 2],
    facing: Vec3,
    /// How far from the bone the pointer took hold, and how much further is a full step.
    from: f32,
    reach: f32,
    /// How plump the creature was.
    fat: f32,
}

impl Studio {
    /// How bony or plump the creature is, from -1 to 1.
    pub fn fat(&self) -> f32 {
        self.armature.fat()
    }

    /// Makes the whole creature bonier or plumper. Returns false if its file keeps that
    /// from changing. Finish with [`release_fat`](Self::release_fat).
    pub fn set_fat(&mut self, fat: f32) -> bool {
        let fat = if fat.abs() < MIDDLE { 0.0 } else { fat };
        let fat = (fat.clamp(-1.0, 1.0) * 100.0).round() / 100.0;
        if self.grab.is_none() {
            // It counts as reshaping the first joint, and is saved and undone like that.
            let at = self.armature.joint_at_rest(Armature::ROOT).position;
            self.grab = Some(self.hold(Armature::ROOT, Tool::Stretch, at, Vec3::Z));
        }
        if let Some(document) = &mut self.document
            && !document.set_fat(fat)
        {
            return false;
        }
        self.armature.set_fat(fat);
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// Takes hold of the flesh under a ray. Returns false if there is none.
    pub fn press_fat(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        self.kneading = self.knead(camera, ray);
        self.kneading.is_some()
    }

    fn knead(&self, camera: &OrbitCamera, ray: Vec3) -> Option<Kneading> {
        let hit = self.flesh.raycast(camera.eye(), ray)?;
        let weights = self.flesh.weights(hit, 0.0);
        let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let bone = [part.posed.start(), part.posed.end()];
        let [_, _, facing] = camera.axes();
        let (_, size) = self.flesh.bounding_sphere();
        let [a, b] = part.posed.radii();
        Some(Kneading {
            bone,
            facing,
            from: away_from(bone, facing, camera.eye(), ray)?,
            reach: a.max(b).max(REACH * size),
            fat: self.fat(),
        })
    }

    /// Makes the creature as plump as the pointer pulls the flesh in hand away from its
    /// bone. Returns false if its file keeps that from changing.
    pub fn pull_fat(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some(kneading) = &self.kneading else {
            return true;
        };
        let away = away_from(kneading.bone, kneading.facing, origin, ray);
        let Some(by) = away.map(|away| (away - kneading.from) / kneading.reach) else {
            return true;
        };
        // A click that shakes a little changes nothing.
        if self.grab.is_none() && by.abs() < 0.03 {
            return true;
        }
        let fat = kneading.fat + by;
        self.set_fat(fat)
    }

    /// Lets go of the flesh, and saves the creature if it has a file.
    pub fn release_fat(&mut self) -> Result<(), SaveError> {
        self.kneading = None;
        self.drop_joint()
    }
}
