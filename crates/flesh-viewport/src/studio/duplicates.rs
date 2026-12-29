//! Doing the work that was put into one limb to others, each to its own size.

use std::sync::Arc;

use flesh_kernel::{Alike, Armature, Clay, Echo, JointId, Pose, Scar, Vec3};

use flesh_creature::Work;

use crate::OrbitCamera;

use super::{Body, Change, Studio, own_points};

/// Limbs that were made like another one, one after the other.
#[derive(Clone)]
pub(super) struct Run {
    from: Arc<str>,
    onto: Vec<Arc<str>>,
    /// How many changes and strokes there were right after.
    after: [usize; 2],
}

impl Studio {
    /// The limb that others are to be made like, by the joint that it starts at.
    pub fn finished(&self) -> Option<JointId> {
        self.armature.find(self.finished.as_deref()?)
    }

    pub fn set_finished(&mut self, limb: Option<JointId>) {
        self.finished = limb.map(|limb| self.armature.name(limb).into());
    }

    /// The limb under a place in the view.
    pub fn limb_under(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<JointId> {
        let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
        let handle = self.handle_under(eye, ray, false);
        self.whole_limb(handle.or_else(|| self.solid_under(eye, ray))?)
    }

    /// The limbs like this one, without itself. With the mirror on, also without the one
    /// across from it, which is the same anyway.
    pub fn others_like(&self, first: JointId) -> Vec<JointId> {
        let twin = self.across_from(first);
        let mut others = self.limbs_like(first);
        others.retain(|limb| *limb != first && Some(*limb) != twin);
        others
    }

    fn across_from(&self, limb: JointId) -> Option<JointId> {
        let twin = self.armature.twin(self.armature.name(limb));
        let twin = twin.filter(|_| self.mirror)?;
        self.armature.find(&twin).filter(|twin| *twin != limb)
    }

    /// The limbs that get it when `limb` is made like the one that is done. A hand stands
    /// for the arm that it is on if it is an arm that is done. Empty if there is nothing to do.
    pub fn to_make_like_it(&self, limb: JointId) -> Vec<JointId> {
        let Some(first) = self.finished() else {
            return Vec::new();
        };
        let up = |limb: &JointId| {
            let home = self.armature.name(self.armature.parent_of(*limb)?);
            self.armature
                .find(&format!("{}.0", home.split('.').next()?))
        };
        let homes = || std::iter::successors(Some(limb), up);
        let twin = self.across_from(first);
        if homes().any(|limb| limb == first || Some(limb) == twin) {
            return Vec::new();
        }
        let like = self.limbs_like(first);
        let limb = homes().find(|limb| like.contains(limb)).unwrap_or(limb);
        let both = [Some(limb), self.across_from(limb)];
        both.into_iter().flatten().collect()
    }

    /// The bones of a limb and of all that hangs on it.
    pub fn tree_lines(&self, first: JointId) -> Vec<Vec<Vec3>> {
        let joints = self.armature.joints(&self.pose);
        let mut on = vec![first];
        // Joints come after what they grow from.
        for (joint, _) in &joints {
            if self
                .armature
                .parent_of(*joint)
                .is_some_and(|p| on.contains(&p))
            {
                on.push(*joint);
            }
        }
        let place = |joint: JointId| {
            let found = joints.iter().find(|(other, _)| *other == joint);
            found.map(|(_, at)| *at)
        };
        let bones = joints
            .iter()
            .filter(|(joint, _)| *joint != first && on.contains(joint));
        let lines = bones
            .filter_map(|(joint, at)| Some(vec![place(self.armature.parent_of(*joint)?)?, *at]));
        lines.collect()
    }

    /// Makes more limbs like the one that is done. As long as nothing else is done in
    /// between, all of them are one step to undo. See [`duplicate`](Self::duplicate).
    pub fn duplicate_more(&mut self, onto: &[JointId]) -> Option<usize> {
        self.drop_joint();
        let from = self.finished.clone()?;
        let now = [self.changes.len(), self.strokes.len()];
        let run = self.duplicated.take();
        let run = run.filter(|run| run.from == from && run.after == now && self.undone.is_empty());
        let mut names: Vec<Arc<str>> = run.iter().flat_map(|run| run.onto.clone()).collect();
        for limb in onto {
            let name = self.armature.name(*limb).into();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if run.is_some() {
            self.undo();
        }
        let find = |studio: &Self, names: &[Arc<str>]| -> Vec<JointId> {
            let names = names.iter();
            names
                .filter_map(|name| studio.armature.find(name))
                .collect()
        };
        let first = self.armature.find(&from)?;
        let count = self.duplicate(first, &find(self, &names));
        if count.is_none() {
            // Those from before stay.
            if run.is_some() {
                self.redo();
            }
            self.duplicated = run;
            return None;
        }
        let after = [self.changes.len(), self.strokes.len()];
        // If there was nothing to do, there is no step for the next one to join.
        self.duplicated = (run.is_some() || after != now).then_some(Run {
            from,
            onto: names,
            after,
        });
        count
    }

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
        self.drop_joint();
        let before = self.body();
        let document = self.document.as_mut()?;
        let steps = document.steps();
        let works = document.duplicate(&own, &others, self.mirror);
        let built = document.build();
        let points = own_points(&built);
        let (Some(works), Some(armature)) = (works, built.armature) else {
            document.cancel();
            return None;
        };
        document.release();
        let is_reshaped = document.steps() != steps;
        let shown = self.edit_layers().into_iter();
        let shown = shown.filter(|it| it.layer.is_some_and(|layer| !layer.is_hidden));
        let shown: Vec<String> = shown.map(|layer| layer.name).collect();
        let mut copies = copies_of(&self.strokes, &works, &armature, &shown);
        for stroke in &mut copies {
            // What comes and goes with something else already still does.
            if stroke.iter().all(|scar| scar.slider().is_none()) {
                self.onto_layer(stroke);
            }
        }
        if !is_reshaped && copies.is_empty() {
            return Some(works.len());
        }
        let pose = self.pose.carried(&before.armature, &armature);
        let pose = std::mem::replace(&mut self.pose, pose);
        // If only sculpting went across, the file has no step to undo. It would take back what
        // was done before this.
        let change = match is_reshaped {
            true => Change::Bones(before, pose, self.strokes.clone()),
            false => Change::Scars(self.strokes.clone()),
        };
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
///
/// Those that are there already are left out, also if they are on one of the `layers`.
fn copies_of(
    strokes: &[Vec<Scar>],
    works: &[Work],
    body: &Armature,
    layers: &[String],
) -> Vec<Vec<Scar>> {
    let Ok(flesh) = body.compile_posed(&Pose::default()) else {
        return Vec::new();
    };
    let bones = body.compile_bones(&Pose::default(), &flesh);
    let clay = Clay::new(flesh.clone());
    let body_of = |scar: &Scar| if scar.is_in_bone() { &bones } else { &flesh };
    let joint = |limb: &String| body.find(&format!("{limb}.0"));
    let alikes = works.iter().map(|work| {
        let new = work.copies.iter().map(|(both, _)| both);
        let pairs = work.limbs.iter().chain(new);
        let pairs = pairs.filter_map(|[own, there]| Some([joint(own)?, joint(there)?]));
        let pairs: Vec<_> = pairs.collect();
        Alike::of(body, &pairs, work.is_flipped).map(Arc::new)
    });
    let alikes: Vec<_> = alikes.collect();
    let had = strokes.iter().flatten();
    let had: Vec<_> = had.map(|scar| (scar, scar.places(body_of(scar)))).collect();
    let is_layered = |old: &Scar| {
        old.slider()
            .is_some_and(|s| layers.iter().any(|l| **l == **s))
    };
    let is_same = |copy: &Scar, old: &Scar, at: &[Option<Vec3>]| {
        let near = 0.25 * copy.width();
        let is_near = |[a, b]: [Option<&Option<Vec3>>; 2]| match [a, b] {
            [Some(Some(a)), Some(Some(b))] => a.distance(*b) < near,
            _ => false,
        };
        copy.brush() == old.brush()
            && copy.is_in_bone() == old.is_in_bone()
            && copy.mask() == old.mask()
            && (copy.slider() == old.slider() || copy.slider().is_none() && is_layered(old))
            && copy.hair().is_some() == old.hair().is_some()
            && (copy.width() - old.width()).abs() < near
            && {
                let own = copy.places(body_of(copy));
                let middle = |all: &[Option<Vec3>]| all.len() / 2;
                is_near([own.first(), at.first()])
                    && is_near([own.last(), at.last()])
                    && is_near([own.get(middle(&own)), at.get(middle(at))])
            }
    };
    let mut copies = Vec::new();
    for stroke in strokes {
        for (work, alike) in works.iter().zip(&alikes) {
            let on_limb = |scar: &Scar| {
                if scar.is_in_bone() {
                    return None;
                }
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
                let copy = on_limb(scar).or_else(|| work.carry(scar, body_of(scar)))?;
                copy.is_visible().then_some(copy)
            });
            // What came along the last time is there already.
            let copy = copy.filter(|copy| !had.iter().any(|(old, at)| is_same(copy, old, at)));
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
    use flesh_creature::EditLayer;
    use flesh_kernel::{Anchor, Brush, Coords};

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
    fn sculpted_bones_go_to_the_other_fingers_too() {
        let mut studio = Creature::demo().studio;
        let [index, middle] =
            ["index.0", "middle.0"].map(|name| studio.armature.find(name).unwrap());
        let flesh = studio.armature.compile().unwrap();
        let on = |studio: &Studio, bone: &str| {
            let bones = studio.armature.compile_bones(&Pose::default(), &flesh);
            bones.part(bone).expect("it is there").rest.clone()
        };
        let own = on(&studio, "index.2");
        let mut scar = Scar::sculpting(Brush::Clay, own.radii()[0], 0.8).put_in_bone(true);
        for t in [0.4, 0.5, 0.6] {
            let coords = Coords {
                t,
                direction: Vec3::Z,
                height: 0.0,
            };
            let anchor = Anchor {
                bone: "index.2".into(),
                coords,
                weight: 1.0,
            };
            scar.extend(vec![anchor]);
        }
        studio.strokes.push(vec![scar.clone()]);
        assert_eq!(studio.duplicate(index, &[middle]), Some(1));
        let on_bones = |studio: &Studio| -> Vec<Scar> {
            let all = studio.strokes.iter().flatten();
            all.filter(|scar| scar.is_in_bone()).cloned().collect()
        };
        let both = on_bones(&studio);
        assert_eq!(both.len(), 2);
        let copy = &both[1];
        assert_eq!(&*copy.points()[1][0].bone, "middle.2");
        let there = on(&studio, "middle.2");
        let ratio = (there.radii()[0] + there.radii()[1]) / (own.radii()[0] + own.radii()[1]);
        assert!((copy.width() / scar.width() / ratio - 1.0).abs() < 1e-3);
        // Doing it again adds nothing.
        studio.duplicate(index, &[middle]);
        assert_eq!(on_bones(&studio).len(), 2);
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

        // Doing it again changes nothing.
        let after = studio.strokes.len();
        assert_eq!(studio.duplicate(index, &[ring]), Some(1));
        assert_eq!(studio.strokes.len(), after);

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
    #[test]
    fn undoing_only_sculpting_leaves_what_was_done_before() {
        let mut studio = Creature::demo().studio;
        let [index, ring] = ["index.0", "ring.0"].map(|joint| studio.armature.find(joint).unwrap());
        assert_eq!(studio.duplicate(index, &[ring]), Some(1));
        // Something else in the file, and then the same settings on both, but new sculpting.
        let thumb = studio.handle_named("thumb.2").unwrap();
        assert!(studio.set_tone(thumb, 0.9));
        studio.drop_joint();
        line_on(&mut studio, "index.2");
        let text = studio.contents();
        let [changes, strokes] = [studio.changes.len(), studio.strokes.len()];
        assert_eq!(studio.duplicate(index, &[ring]), Some(1));
        assert_eq!(studio.strokes.len(), strokes + 1);
        let done = studio.contents();
        studio.undo();
        assert_eq!(studio.contents(), text);
        studio.redo();
        assert_eq!(studio.contents(), done);

        // With nothing left to do there is nothing to undo either.
        studio.set_finished(Some(index));
        assert_eq!(studio.duplicate_more(&[ring]), Some(1));
        assert_eq!(studio.duplicate_more(&[ring]), Some(1));
        assert_eq!(studio.contents(), done);
        assert_eq!(studio.changes.len(), changes + 1);
    }

    #[test]
    fn sculpting_goes_on_the_layer_in_hand_and_hides_with_it() {
        let mut studio = Creature::demo().studio;
        line_on(&mut studio, "index.2");
        let bare = front(&studio, "ring.2");
        let [index, ring] = ["index.0", "ring.0"].map(|joint| studio.armature.find(joint).unwrap());
        assert!(studio.add_layer());
        let layer = studio.layer_in_hand().unwrap().name;
        assert_eq!(studio.duplicate(index, &[ring]), Some(1));
        studio.finish_clay();
        assert!(front(&studio, "ring.2") > bare + 0.1);

        // It is there, whatever is in hand.
        let count = studio.strokes.len();
        assert_eq!(studio.duplicate(index, &[ring]), Some(1));
        assert!(studio.pick_layer(None));
        assert_eq!(studio.duplicate(index, &[ring]), Some(1));
        assert_eq!(studio.strokes.len(), count);

        let hidden = EditLayer {
            is_hidden: true,
            is_locked: false,
        };
        assert!(studio.set_layer(&layer, hidden));
        studio.finish_clay();
        assert!((front(&studio, "ring.2") - bare).abs() < 1e-3);
        assert!(front(&studio, "index.2") > bare + 0.05);
    }
}
