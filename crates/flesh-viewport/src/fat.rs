//! Making the whole creature, or a part of it, bonier or plumper.

use flesh_kernel::{Armature, JointId, Vec3};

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
    /// For fat in one place, the points around it, how much each goes along, and how much
    /// plumper each was than the creature.
    spot: Option<Vec<(JointId, f32, f32)>>,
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
        self.hold_all();
        if let Some(document) = &mut self.document
            && !document.set_fat(fat)
        {
            return false;
        }
        self.armature.set_fat(fat);
        self.reshaped();
        true
    }

    /// Whether a drag only fattens the place that it takes hold of.
    pub fn fattens_spot(&self) -> bool {
        self.fattens_spot
    }

    pub fn fatten_spot(&mut self, only: bool) {
        self.fattens_spot = only;
        self.stuff(false);
    }

    /// It counts as reshaping the first joint, and is saved and undone like that.
    pub(crate) fn hold_all(&mut self) {
        if self.grab.is_none() {
            let at = self.armature.joint_at_rest(Armature::ROOT).position;
            self.grab = Some(self.hold(Armature::ROOT, Tool::Stretch, at, Vec3::Z));
        }
    }

    pub(crate) fn reshaped(&mut self) {
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
    }

    /// Makes each of these joints so much plumper than the whole creature, and their twins
    /// if the mirror is on.
    pub(crate) fn set_fat_at(&mut self, spots: &[(JointId, f32)]) -> bool {
        self.hold_all();
        let name = |joint: JointId| self.armature.name(joint).to_owned();
        let named: Vec<_> = spots.iter().map(|(at, fat)| (name(*at), *fat)).collect();
        let twins = named
            .iter()
            .map(|(at, fat)| Some((self.other(at)?.to_string(), *fat)));
        let twins: Option<Vec<_>> = twins.collect();
        if let Some(document) = &mut self.document {
            if !document.set_fat_at(&named) {
                return false;
            }
            if let Some(twins) = twins {
                document.also(|document| document.set_fat_at(&twins));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            for (joint, fat) in spots {
                self.armature.set_fat_at(*joint, *fat);
            }
        }
        self.reshaped();
        true
    }

    /// The points on either side of a place on the bone that leads to `end`, and how much
    /// each goes along with it.
    pub(crate) fn around(&self, end: &str, hit: Vec3) -> Option<Vec<(JointId, f32)>> {
        let armature = &self.armature;
        let joints = armature.joints(&self.pose);
        let is_point = |joint: &JointId| self.points.contains(joint);
        let bone = armature.find(end)?;
        // Curves and muscles have joints that are not points.
        let mut after = bone;
        while !is_point(&after) {
            let mut next = joints.iter().map(|(joint, _)| *joint);
            after = next.find(|joint| {
                armature.parent_of(*joint) == Some(after) && !armature.is_sprout(*joint)
            })?;
        }
        let mut before = armature.parent_of(bone);
        while let Some(joint) = before.filter(|joint| !is_point(joint)) {
            before = armature.parent_of(joint);
        }
        if self.document.is_some() {
            // What it grows from is another limb.
            let limb = |joint: JointId| armature.name(joint).split('.').next();
            before = before.filter(|joint| limb(*joint) == limb(after));
        }
        let Some(before) = before else {
            return Some(vec![(after, 1.0)]);
        };
        let place = |joint: JointId| joints.iter().find(|(j, _)| *j == joint).map(|(_, at)| *at);
        let (from, to) = (place(before)?, place(after)?);
        let along = to - from;
        let at = hit - from;
        let t = (at.dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0);
        // So that the place itself changes by all of it.
        let all = t * t + (1.0 - t) * (1.0 - t);
        Some(vec![(before, (1.0 - t) / all), (after, t / all)])
    }

    /// Takes hold of the flesh under a ray. Returns false if there is none.
    pub fn press_fat(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        self.kneading = self.knead(camera, ray);
        self.kneading.is_some()
    }

    fn knead(&self, camera: &OrbitCamera, ray: Vec3) -> Option<Kneading> {
        let hit = self.seen().raycast(camera.eye(), ray)?;
        let weights = self.flesh().weights(hit, 0.0);
        let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let bone = [part.posed.start(), part.posed.end()];
        let [_, _, facing] = camera.axes();
        let (_, size) = self.flesh().bounding_sphere();
        let [a, b] = part.posed.radii();
        let was = |(joint, share)| (joint, share, self.armature.joint_at_rest(joint).fat);
        let spot = match self.fattens_spot {
            true => {
                let spot = self.around(&part.name, hit)?;
                Some(spot.into_iter().map(was).collect())
            }
            false => None,
        };
        Some(Kneading {
            bone,
            facing,
            from: away_from(bone, facing, camera.eye(), ray)?,
            reach: a.max(b).max(REACH * size),
            fat: self.fat(),
            spot,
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
        let whole = kneading.fat;
        let Some(spot) = &kneading.spot else {
            return self.set_fat(whole + by);
        };
        let spots = spot.iter().map(|(joint, share, was)| {
            // More than there can be would take a long drag to get rid of again.
            let fat = (whole + was + by * share).clamp(-1.0, 1.0) - whole;
            let fat = if fat.abs() < MIDDLE { 0.0 } else { fat };
            (*joint, (fat * 100.0).round() / 100.0)
        });
        let spots: Vec<_> = spots.collect();
        self.set_fat_at(&spots)
    }

    /// Lets go of the flesh.
    pub fn release_fat(&mut self) {
        self.kneading = None;
        self.drop_joint();
    }
}
