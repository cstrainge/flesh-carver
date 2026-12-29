//! Doing the work that was put into one limb to others, each to its own size.

use std::sync::Arc;

use flesh_kernel::{Alike, Armature, Clay, Echo, JointId, Pose, Scar};

use flesh_creature::Work;

use super::{Body, Change, Studio, own_points};

impl Studio {
    /// Makes other limbs like the one that starts at `from`: its claws, plates and muscles,
    /// what its flesh is like, and all that was sculpted. Each keeps its own size, place and
    /// pose. With the mirror on, the limbs across from them get it too. One step to undo.
    ///
    /// Returns how many limbs got it, or `None` if something in the creature's file keeps
    /// them from having it.
    pub fn duplicate(&mut self, from: JointId, onto: &[JointId]) -> Option<usize> {
        let limb = |joint: JointId| {
            let name = self.armature.name(joint);
            Some(name.rsplit_once('.')?.0.to_owned())
        };
        let own = limb(from)?;
        let others: Vec<_> = onto.iter().filter_map(|joint| limb(*joint)).collect();
        let others: Vec<_> = others.iter().map(|limb| &**limb).collect();
        let before = self.body();
        let document = self.document.as_mut()?;
        let works = document.duplicate(&own, &others, self.mirror);
        let built = document.build();
        let points = own_points(&built);
        let (Some(works), Some(armature)) = (works, built.armature) else {
            document.cancel();
            return None;
        };
        document.release();
        let copies = copies_of(&self.strokes, &works, &armature);
        let pose = self.pose.carried(&before.armature, &armature);
        let pose = std::mem::replace(&mut self.pose, pose);
        let change = Change::Bones(before, pose, self.strokes.clone());
        self.strokes.extend(copies);
        self.changes.push((self.strokes.len(), change));
        self.undone.clear();
        self.set_body(Body { armature, points });
        self.repose();
        Some(works.len())
    }
}

/// All that was carved into a limb, on each of the limbs that got its work. Every copy is a
/// stroke of its own, so that each limb can be changed alone afterwards.
fn copies_of(strokes: &[Vec<Scar>], works: &[Work], body: &Armature) -> Vec<Vec<Scar>> {
    let Ok(flesh) = body.compile_posed(&Pose::default()) else {
        return Vec::new();
    };
    let clay = Clay::new(flesh.clone());
    let joint = |limb: &String| body.find(&format!("{limb}.0"));
    let alikes = works.iter().map(|work| {
        let new = work.copies.iter().map(|(both, _)| both);
        let pairs = work.limbs.iter().chain(new);
        let pairs = pairs.filter_map(|[own, there]| Some([joint(own)?, joint(there)?]));
        let pairs: Vec<_> = pairs.collect();
        Alike::of(body, &pairs, work.is_flipped).map(Arc::new)
    });
    let alikes: Vec<_> = alikes.collect();
    let mut copies = Vec::new();
    for stroke in strokes {
        for (work, alike) in works.iter().zip(&alikes) {
            let on_limb = |scar: &Scar| {
                let holder = &scar.points().first()?.first()?.bone;
                let alike = alike.as_ref()?;
                if flesh.plate(holder).is_some() || !alike.has(holder) {
                    return None;
                }
                let mut echo = Echo::new(alike.clone());
                echo.follow(&clay, &clay.fitted(scar));
                Some(clay.measured(echo.scar()?))
            };
            let copy = stroke.iter().filter_map(|scar| {
                let copy = on_limb(scar).or_else(|| work.carry(scar, &flesh))?;
                copy.is_visible().then_some(copy)
            });
            let copy: Vec<_> = copy.collect();
            if !copy.is_empty() {
                copies.push(copy);
            }
        }
    }
    copies
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Brush, Coords, Vec3};

    use super::*;
    use crate::shelf::Creature;

    /// Sculpts a line along the front of a bone.
    fn line_on(studio: &mut Studio, bone: &str) {
        let rest = studio.armature.compile().unwrap();
        let rest = rest.part(bone).expect("it is there").rest.clone();
        let mut scar = Scar::sculpting(Brush::Inflate, 0.6 * rest.radii()[0], 0.8);
        for i in 0..20 {
            let q = rest.point(Coords {
                t: 0.3 + 0.02 * i as f32,
                direction: Vec3::Z,
                height: 0.0,
            });
            scar.extend(studio.clay.bind(q));
        }
        let scar = studio.clay.measured(&scar);
        studio.strokes.push(vec![scar]);
        studio.repose();
    }

    /// How thick the front of a bone is halfway, next to its own thickness.
    fn front(studio: &Studio, bone: &str) -> f32 {
        let rest = &studio.flesh().part(bone).expect("it is there").posed;
        let [a, b] = rest.radii();
        let place = |height| {
            rest.point(Coords {
                t: 0.5,
                direction: Vec3::Z,
                height,
            })
        };
        let [out, on] = [4.0 * a, -a].map(place);
        let hit = studio.flesh().raycast(out, (on - out).normalize());
        hit.expect("it is thick").distance(place(0.0)) / (0.5 * (a + b))
    }

    #[test]
    fn sculpting_goes_to_the_other_fingers_and_each_can_change_alone() {
        let mut studio = Creature::demo().studio;
        let bone = |finger: &str| format!("{finger}.2");
        let fingers = ["index", "middle", "ring", "pinky"];
        let bare = fingers.map(|finger| front(&studio, &bone(finger)));
        line_on(&mut studio, "index.2");
        let text = studio.contents();
        let count = studio.strokes.len();
        let [index, middle, ring, pinky] =
            fingers.map(|finger| studio.armature.find(&format!("{finger}.0")).unwrap());
        assert_eq!(studio.duplicate(index, &[middle, ring, pinky]), Some(3));
        studio.finish_clay();
        let now = fingers.map(|finger| front(&studio, &bone(finger)));
        let own = now[0] - bare[0];
        assert!(own > 0.1, "{own}");
        for i in 1..4 {
            let there = now[i] - bare[i];
            assert!(
                (there - own).abs() < 0.4 * own,
                "{} {there} {own}",
                fingers[i]
            );
        }

        // One step takes it all back.
        studio.undo();
        assert_eq!(studio.strokes.len(), count);
        assert_eq!(studio.contents(), text);
        studio.redo();
        studio.finish_clay();
        assert!((front(&studio, "ring.2") - now[2]).abs() < 1e-3);
        assert!(studio.strokes.len() >= count + 3);

        // From now on they are on their own.
        line_on(&mut studio, "ring.2");
        assert!(front(&studio, "ring.2") > now[2] + 0.02);
        assert!((front(&studio, "middle.2") - now[1]).abs() < 1e-3);
    }
}
