//! Soft things inside of a body that hold its skin out, like guts, or a throat full of air.

use std::sync::Arc;

use glam::{Quat, Vec3};

use crate::{Armature, Field, Seat, TaperedCapsule, mirrored};

/// A lump inside of a limb. Skin does not go into it, so a full one stands out, and where an
/// empty one was, [tight](Armature::set_tight) skin sinks in.
#[derive(Clone, Debug, PartialEq)]
pub struct Sac {
    pub name: Arc<str>,
    /// The bone that it is on, and how far along that.
    pub home: Arc<str>,
    pub along: f32,
    /// Where its middle is from there, and how far it goes each way when it is full: side,
    /// along and front of the bone, relative to how thick the limb is there.
    pub at: Vec3,
    pub size: Vec3,
    /// How full it is, from 0 to [`FULLEST`](Self::FULLEST). At 1 it is as big as it says.
    pub full: f32,
}

impl Sac {
    /// Beyond this it would burst.
    pub const FULLEST: f32 = 2.0;
    /// The least and the most that it goes each way.
    pub const SIZES: [f32; 2] = [0.1, 4.0];
    /// How far from the bone it can be.
    pub const FAR: f32 = 3.0;
    /// How big a new one is.
    const NEW: Vec3 = Vec3::new(0.75, 0.9, 0.75);
    /// How far a new one is from the bone, next to the skin.
    const DEEP: f32 = 0.55;

    /// One below a point of the skin of a posed body. `None` if there is no bone there.
    pub fn below(name: impl Into<Arc<str>>, flesh: &Field, p: Vec3) -> Option<Self> {
        let weights = flesh.weights(p, 0.0);
        let bones = weights.into_iter().filter(|(part, _)| !part.is_muscle);
        let (part, _) = bones.max_by(|a, b| a.1.total_cmp(&b.1))?;
        let along = part.posed.coords(p).t.clamp(0.0, 1.0);
        let (seat, thick) = Self::footing(flesh, &part.name, along)?;
        Some(Self {
            name: name.into(),
            home: part.name.clone(),
            along,
            at: seat.inside(p) / thick * Self::DEEP,
            size: Self::NEW,
            full: 1.0,
        })
    }

    /// The place on a posed bone, and how thick the limb is there.
    fn footing(flesh: &Field, home: &str, along: f32) -> Option<(Seat, f32)> {
        let part = flesh.part(home)?;
        let [from, to] = part.posed.radii();
        let thick = (from + (to - from) * along).max(1e-4);
        Some((Seat::on(&part.posed, along), thick))
    }

    /// Where it is in a posed body. `None` if its bone is not in that.
    pub fn place(&self, flesh: &Field) -> Option<PosedSac> {
        let (seat, thick) = Self::footing(flesh, &self.home, self.along)?;
        Some(self.lump(seat, thick))
    }

    /// Where it is on the resting bone.
    pub(crate) fn at_rest(&self, bone: &TaperedCapsule) -> PosedSac {
        let [from, to] = bone.radii();
        let thick = (from + (to - from) * self.along).max(1e-4);
        self.lump(Seat::on(bone, self.along), thick)
    }

    /// The same one, moved by so much in the world.
    pub fn moved(&self, flesh: &Field, by: Vec3) -> Option<Self> {
        let (seat, thick) = Self::footing(flesh, &self.home, self.along)?;
        let at = self.at + seat.turn.inverse() * by / thick;
        Some(Self {
            at: at.clamp_length_max(Self::FAR),
            ..self.clone()
        })
    }

    fn lump(&self, seat: Seat, thick: f32) -> PosedSac {
        PosedSac {
            center: seat.outside(self.at * thick),
            turn: seat.turn,
            size: self.size * thick * self.full,
        }
    }

    /// The one on the other side, or `None` if it is in the middle.
    pub fn twin(&self, body: &Armature) -> Option<Self> {
        let home = body.twin(&self.home)?;
        (home != self.home || self.at.x != 0.0).then(|| Self {
            home,
            at: mirrored(self.at),
            ..self.clone()
        })
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        if !(self.at.is_finite() && self.along.is_finite() && self.full.is_finite()) {
            Some("every number must be finite")
        } else if !(self.size.is_finite() && self.size.min_element() > 0.0) {
            Some("size must be positive")
        } else {
            None
        }
    }
}

/// Where a [`Sac`] is, and how far it goes each way from its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PosedSac {
    pub center: Vec3,
    pub turn: Quat,
    pub size: Vec3,
}

impl PosedSac {
    /// Whether there is so little in it that it is as good as gone.
    pub(crate) fn is_empty(&self) -> bool {
        self.size.min_element() < 1e-5
    }

    /// About how far away it is, below 0 inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        let q = self.turn.inverse() * (p - self.center);
        let near = (q / self.size).length();
        let slope = (q / (self.size * self.size)).length();
        if slope < 1e-9 {
            return -self.size.min_element();
        }
        near * (near - 1.0) / slope
    }

    /// How far it is from a point inside of it to where a ray leaves it. 0 from outside.
    pub fn way_out(&self, p: Vec3, ray: Vec3) -> f32 {
        let q = self.turn.inverse() * (p - self.center) / self.size;
        let ray = self.turn.inverse() * ray / self.size;
        let left = 1.0 - q.length_squared();
        if left <= 0.0 {
            return 0.0;
        }
        let (a, b) = (ray.length_squared(), q.dot(ray));
        ((b * b + a * left).sqrt() - b) / a.max(1e-12)
    }

    /// How far along a ray it starts, if the ray hits it.
    pub fn raycast(&self, from: Vec3, ray: Vec3) -> Option<f32> {
        let q = self.turn.inverse() * (from - self.center) / self.size;
        let ray = self.turn.inverse() * ray / self.size;
        let (a, b, c) = (ray.length_squared(), q.dot(ray), q.length_squared() - 1.0);
        let root = (b * b - a * c).max(-1.0);
        (root >= 0.0 && !self.is_empty())
            .then(|| (-b - root.sqrt()) / a)
            .filter(|away| *away > 0.0)
    }
}

impl Armature {
    pub fn sacs(&self) -> &[Sac] {
        &self.sacs
    }

    /// Changes the one by that name. Returns false if there is none.
    pub fn set_sac(&mut self, sac: Sac) -> bool {
        let own = self.sacs.iter_mut().find(|own| own.name == sac.name);
        own.map(|own| *own = sac).is_some()
    }

    /// Takes out the one by that name. Returns false if there is none.
    pub fn remove_sac(&mut self, name: &str) -> bool {
        let count = self.sacs.len();
        self.sacs.retain(|sac| *sac.name != *name);
        self.sacs.len() < count
    }

    /// Puts something soft in a limb.
    pub fn add_sac(&mut self, sac: Sac) {
        self.sacs.push(sac);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_out_ends_on_its_skin() {
        let lump = PosedSac {
            center: Vec3::new(0.1, 0.2, 0.0),
            turn: Quat::from_rotation_z(0.7),
            size: Vec3::new(0.1, 0.2, 0.3),
        };
        for (i, ray) in [Vec3::X, Vec3::Y, Vec3::new(0.6, 0.0, 0.8)]
            .into_iter()
            .enumerate()
        {
            let p = lump.center + Vec3::splat(0.01 * i as f32);
            let out = lump.way_out(p, ray);
            assert!(out > 0.05 && lump.distance(p + ray * out).abs() < 1e-5);
            let from = p - ray;
            let hit = from + ray * lump.raycast(from, ray).unwrap();
            assert!(lump.distance(hit).abs() < 1e-4);
        }
        assert_eq!(lump.way_out(Vec3::ONE, Vec3::X), 0.0);
    }
}
