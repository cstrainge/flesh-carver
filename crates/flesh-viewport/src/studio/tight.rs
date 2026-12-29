//! Skin that is pulled tight over what is inside.

use super::Studio;

impl Studio {
    /// How tight the skin is, from 0 for as it was shaped to 1.
    pub fn tight(&self) -> f32 {
        self.armature.tight()
    }

    /// Pulls all of the skin tighter or lets it go. Returns false if the creature's file keeps
    /// that from changing. It shows once the clay is made, see [`tend_clay`](Self::tend_clay).
    /// Finish with [`release_fat`](Self::release_fat).
    pub fn set_tight(&mut self, tight: f32) -> bool {
        let tight = (tight.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        self.hold_all();
        if let Some(document) = &mut self.document
            && !document.set_tight(tight)
        {
            return false;
        }
        self.armature.set_tight(tight);
        self.reshaped();
        true
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::Vec3;

    use crate::{Studio, clawed_arm};

    /// How far in the skin is at places all around the creature, seen from outside.
    fn looks(studio: &Studio) -> Vec<Option<f32>> {
        let (center, radius) = studio.flesh().bounding_sphere();
        let look = |i: usize| {
            let turn = i as f32 * 2.4;
            let up = 1.0 - (i as f32 + 0.5) / 100.0;
            let side = (1.0 - up * up).sqrt();
            let out = Vec3::new(side * turn.cos(), up, side * turn.sin());
            let from = center + out * 2.0 * radius;
            let at = studio.flesh().raycast(from, -out)?;
            Some(at.distance(from))
        };
        (0..200).map(look).collect()
    }

    #[test]
    fn tight_skin_shows_and_undo_takes_it_back() {
        let mut studio = Studio::new(clawed_arm());
        let then = looks(&studio);
        assert!(studio.set_tight(0.8));
        studio.release_fat();
        studio.finish_clay();
        let tight = looks(&studio);
        let pairs = || then.iter().zip(&tight);
        let deeper = pairs().filter(|(a, b)| match (a, b) {
            (Some(a), Some(b)) => b - a > 1e-3,
            (Some(_), None) => true,
            _ => false,
        });
        let seen = then.iter().flatten().count();
        assert!(3 * deeper.count() > seen, "most of the skin went in");
        studio.undo();
        studio.finish_clay();
        assert_eq!(studio.tight(), 0.0);
        assert_eq!(looks(&studio), then);
    }
}
