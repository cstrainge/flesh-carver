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
    use flesh_kernel::{Anchor, Brush, Coords, Pose, Scar, Vec3};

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

    /// How far out the skin is over the front of a bone at `t` along it, next to the limb.
    fn front(studio: &Studio, bone: &str, t: f32) -> f32 {
        let part = &studio.flesh().part(bone).expect("it is there").posed;
        let radius = part.radii()[0];
        let place = |height| {
            part.point(Coords {
                t,
                direction: Vec3::Z,
                height,
            })
        };
        let [from, to] = [4.0 * radius, -radius].map(place);
        let hit = studio.flesh().raycast(from, (to - from).normalize());
        hit.expect("it is thick").distance(place(-radius)) / radius
    }

    #[test]
    fn sculpted_bones_press_through_loose_skin() {
        let mut studio = crate::shelf::Creature::demo().studio;
        studio.finish_clay();
        let count = studio.strokes.len();
        let looks = |studio: &Studio| [0.5, 0.1].map(|t| front(studio, "index.2", t));
        let then = looks(&studio);
        let bones = studio
            .armature
            .compile_bones(&Pose::default(), &studio.armature.compile().unwrap());
        let bone = bones.part("index.2").unwrap().rest.clone();
        let core = bone.radii()[0];
        // A knob halfway, which gets well past the flesh.
        let anchor = Anchor {
            bone: "index.2".into(),
            coords: Coords {
                t: 0.5,
                direction: Vec3::Z,
                height: 0.0,
            },
            weight: 1.0,
        };
        let mut scar = Scar::sculpting(Brush::Inflate, 1.8 * core, 1.0).put_in_bone(true);
        for _ in 0..2 {
            scar.extend(vec![anchor.clone()]);
        }
        let stroke = vec![scar];
        for _ in 0..24 {
            studio.strokes.push(stroke.clone());
        }
        studio.repose();
        studio.finish_clay();
        let now = looks(&studio);
        eprintln!("DBG {then:?} {now:?}");
        assert!(
            now[0] > then[0] + 0.05,
            "the flesh goes along: {then:?} {now:?}"
        );
        let grown = [0, 1].map(|i| now[i] - then[i]);
        assert!(grown[1] < 0.4 * grown[0], "mostly there: {then:?} {now:?}");
        // Further up it gets to the skin.
        for _ in 0..120 {
            studio.strokes.push(stroke.clone());
        }
        studio.repose();
        studio.finish_clay();
        let high = looks(&studio);
        eprintln!("DBG {high:?}");
        assert!(high[0] > now[0] + 0.15, "the knob shows: {now:?} {high:?}");
        // Nothing of it is left when it goes.
        studio.strokes.truncate(count);
        studio.repose();
        studio.finish_clay();
        let after = looks(&studio);
        assert!((after[0] - then[0]).abs() < 0.03, "{then:?} {after:?}");
    }
}
