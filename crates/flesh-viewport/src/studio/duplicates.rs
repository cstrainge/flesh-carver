//! Doing the work that was put into one limb to others, each to its own size.

use std::sync::Arc;

use flesh_kernel::{Alike, Anchor, Armature, Clay, Echo, JointId, Pose, Scar, Vec3};

use flesh_creature::{COPIED, TOUCHES, Work};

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
        // To throw work away has to be asked for each time.
        self.starts_over = false;
    }

    /// The limb under a place in the view.
    pub fn limb_under(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<JointId> {
        let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
        // A claw shows in front of the flesh that it grows from.
        let handle = self.solid_under(eye, ray);
        let handle = handle.or_else(|| self.handle_under(eye, ray, false))?;
        // Unlike a limb that moves as one, it may also grow from something that is locked, as a
        // thumb does from the wrist.
        let (limb, _) = self.handle_name(handle).rsplit_once('.')?;
        let first = self.armature.find(&format!("{limb}.0"))?;
        let is_limb = self.document.is_some() && self.armature.parent_of(first).is_some();
        is_limb.then_some(first)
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
        // A claw that is done is not for the flesh of a finger, but for the claw on it.
        let is_hard = |limb: JointId| self.is_hard(limb);
        let limb = match is_hard(first) == is_hard(limb) {
            true => Some(limb),
            false if is_hard(first) => self.hard_limb_on(limb),
            false => homes().find(|limb| !is_hard(*limb)),
        };
        let limb = limb.filter(|limb| *limb != first && Some(*limb) != twin);
        let both = limb.map(|limb| [Some(limb), self.across_from(limb)]);
        both.into_iter().flatten().flatten().collect()
    }

    /// Whether a limb is solid all along, as a claw or a horn is.
    pub fn is_hard(&self, first: JointId) -> bool {
        let mut joints = self.after_start(self.armature.name(first)).peekable();
        joints.peek().is_some() && joints.all(|joint| self.armature.is_solid(joint))
    }

    /// The first solid limb that grows from this one.
    fn hard_limb_on(&self, limb: JointId) -> Option<JointId> {
        let (name, _) = self.armature.name(limb).rsplit_once('.')?;
        let joints = self.armature.joints(&self.pose).into_iter();
        let mut starts = joints
            .map(|(joint, _)| joint)
            .filter(|joint| self.armature.name(*joint).ends_with(".0") && self.is_hard(*joint));
        starts.find(|start| {
            let home = self.armature.parent_of(*start);
            home.is_some_and(|home| self.armature.name(home).split('.').next() == Some(name))
        })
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
        let count = self.duplicate_well(first, &find(self, &names));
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

    /// Whether the own touches of limbs go when they are copied to again, or `None` as long
    /// as nothing was copied.
    pub fn starts_over(&self) -> Option<bool> {
        let document = self.document.as_ref()?;
        (!document.copied_limbs().is_empty()).then_some(self.starts_over)
    }

    pub fn set_starts_over(&mut self, starts_over: bool) {
        self.starts_over = starts_over;
        // The next one is not the same step any more.
        self.duplicated = None;
    }

    /// Puts copies under the own touches of each limb, or on the layer that the artist has in
    /// hand.
    fn duplicate_well(&mut self, from: JointId, onto: &[JointId]) -> Option<usize> {
        let layer = self.layer_in_hand().map(|layer| layer.name);
        let is_ours = layer.is_none_or(|name| name == COPIED || name == TOUCHES);
        if self.is_shaping() || !is_ours {
            return self.duplicate(from, onto);
        }
        let done = self.duplicate_under(from, onto);
        done.or_else(|| self.duplicate(from, onto))
    }

    /// The limb that starts at a joint.
    fn limb_named(&self, joint: JointId) -> Option<String> {
        let name = self.armature.name(joint);
        Some(name.rsplit_once('.')?.0.to_owned())
    }

    fn duplicate_under(&mut self, from: JointId, onto: &[JointId]) -> Option<usize> {
        self.drop_joint();
        let own = self.limb_named(from)?;
        let others = onto.iter().filter_map(|joint| self.limb_named(*joint));
        let others: Vec<_> = others.collect();
        let others: Vec<_> = others.iter().map(|limb| &**limb).collect();
        let before = self.whole();
        let [mirror, starts_over] = [self.mirror, self.starts_over];
        let document = self.document.as_mut()?;
        let done = document.duplicate_under(&own, &others, mirror, starts_over)?;
        let armature = document.build().armature?;

        // Their places stay, because undo goes by the number of strokes.
        let mut free = Vec::new();
        for (i, stroke) in self.strokes.iter_mut().enumerate() {
            let count = stroke.len();
            stroke.retain(|scar| {
                let holder = scar.points().first().and_then(|point| point.first());
                let limb = holder.and_then(|holder| holder.bone.split('.').next());
                let is_there = limb.is_some_and(|limb| done.parts.contains(limb));
                let goes = match scar.slider() {
                    Some(name) if **name == *COPIED => true,
                    Some(name) if **name != *TOUCHES => false,
                    _ => starts_over,
                };
                !(is_there && goes)
            });
            if count > 0 && stroke.is_empty() {
                free.push(i);
            }
        }
        let shown = self.shown_layers();
        let mut copies = copies_of(&self.strokes, &done.works, &armature, &shown);
        for scar in copies.iter_mut().flatten() {
            if scar.slider().is_none() {
                *scar = scar.on_slider(Some(COPIED.into()));
            }
        }
        let mut copies = copies.into_iter();
        for (i, copy) in free.into_iter().zip(copies.by_ref()) {
            self.strokes[i] = copy;
        }
        self.strokes.extend(copies);

        let is_same = {
            let [old, new] = [&before.strokes, &self.strokes];
            old.iter().flatten().eq(new.iter().flatten())
        };
        let change = match done.is_changed {
            true => Some(Change::Slider(Box::new(before))),
            false if is_same => None,
            false => Some(Change::Scars(before.strokes)),
        };
        if let Some(change) = change {
            self.changes.push((self.strokes.len(), change));
            self.undone.clear();
        }
        self.rebuild();
        Some(done.works.len())
    }

    /// The edit layers that are not hidden.
    fn shown_layers(&self) -> Vec<String> {
        let shown = self.edit_layers().into_iter();
        let shown = shown.filter(|it| it.layer.is_some_and(|layer| !layer.is_hidden));
        shown.map(|layer| layer.name).collect()
    }

    /// Makes other limbs like the one that starts at `from`: its claws, plates and muscles,
    /// what its flesh is like, and all that was sculpted. Each keeps its own size, place and
    /// pose. With the mirror on, the limbs across from them get it too. One step to undo.
    ///
    /// Returns how many limbs got it, or `None` if something in the creature's file keeps
    /// them from having it.
    pub fn duplicate(&mut self, from: JointId, onto: &[JointId]) -> Option<usize> {
        let own = self.limb_named(from)?;
        let others = onto.iter().filter_map(|joint| self.limb_named(*joint));
        let others: Vec<_> = others.collect();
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
        let shown = self.shown_layers();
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
            && copy.row().map(|row| row.count) == old.row().map(|row| row.count)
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
                let alike = alike.as_ref()?;
                let mut echo = Echo::new(alike.clone());
                echo.follow(&clay, &clay.fitted(scar));
                Some(clay.measured(echo.scar()?))
            };
            let copy = stroke.iter().filter_map(|scar| {
                let mut holders = scar.points().iter().filter_map(|point| point.first());
                let is_on = |holder: &Anchor| {
                    let is_limb = alike.as_ref().is_some_and(|it| it.has(&holder.bone));
                    is_limb && flesh.plate(&holder.bone).is_none()
                };
                // One that only runs onto the limb goes there as far as it is on it.
                let starts_on = holders.next().is_some_and(is_on);
                let copy = starts_on.then(|| on_limb(scar)).flatten();
                let copy = copy.or_else(|| work.carry(scar, body_of(scar)));
                let copy = copy.or_else(|| holders.any(is_on).then(|| on_limb(scar))?)?;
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
    use flesh_creature::{Document, EditLayer};
    use flesh_kernel::{Brush, Coords};

    use super::*;
    use crate::shelf::Creature;

    #[test]
    fn a_thumb_on_a_locked_wrist_is_a_limb_too() {
        let studio = Creature::demo().studio;
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        for (joint, limb) in [
            ("thumb.2", Some("thumb.0")),
            ("index.2", Some("index.0")),
            ("arm.1", None),
        ] {
            let handle = studio.handle_named(joint).expect("it is there");
            let place = studio.handles()[handle].position;
            camera.target = place;
            let at = camera.locate(place);
            let found = studio.limb_under(&camera, at);
            assert_eq!(
                found.map(|limb| studio.armature.name(limb)),
                limb,
                "{joint}"
            );
        }
    }

    #[test]
    fn a_click_on_a_claw_is_about_the_claw() {
        let studio = Creature::demo().studio;
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        for finger in ["thumb", "index", "middle", "ring", "pinky"] {
            let claw = format!("claw_{finger}.0");
            let plate = studio.flesh().plate(&claw.replace(".0", ".1"));
            let plate = plate.or_else(|| studio.flesh().plate(&claw));
            camera.target = plate.expect("it has a claw").origin;
            // Wherever the claw is what shows, also close to the flesh around its root.
            let mut count = 0;
            for i in 0..400 {
                let off = |i: i32| (i - 10) as f32 * 0.002;
                let middle = camera.locate(camera.target);
                let at = [middle[0] + off(i % 20), middle[1] + off(i / 20)];
                if studio
                    .solid_under(camera.eye(), camera.ray(at[0], at[1]))
                    .is_some()
                {
                    let limb = studio.limb_under(&camera, at).unwrap();
                    assert!(studio.is_hard(limb), "{finger} at {at:?}");
                    count += 1;
                }
            }
            assert!(count > 10, "only {count} on {finger}");
        }
    }

    #[test]
    fn a_claw_goes_onto_the_claw_of_a_finger_and_not_onto_its_flesh() {
        let mut studio = Creature::demo().studio;
        let find = |studio: &Studio, name: &str| studio.armature.find(name).unwrap();
        let [claw, finger, other] =
            ["claw_thumb.0", "middle.0", "claw_middle.0"].map(|name| find(&studio, name));
        assert!(studio.is_hard(claw) && !studio.is_hard(finger));
        studio.set_finished(Some(claw));
        assert_eq!(studio.to_make_like_it(finger), [other]);
        assert_eq!(studio.to_make_like_it(other), [other]);
        assert!(studio.to_make_like_it(find(&studio, "thumb.0")).is_empty());
        // The other way round a claw stands for the finger that it is on.
        studio.set_finished(Some(find(&studio, "index.0")));
        assert_eq!(studio.to_make_like_it(other), [finger]);

        studio.set_finished(Some(claw));
        let bones = studio.flesh().parts().len();
        assert_eq!(studio.duplicate_more(&[other]), Some(1));
        assert!(!studio.is_hard(find(&studio, "middle.0")));
        assert_eq!(studio.flesh().parts().len(), bones);
    }

    #[test]
    fn a_tendon_stays_on_a_finger_that_becomes_hard() {
        let mut studio = Creature::demo().studio;
        let ends = |studio: &Studio| -> Vec<[Vec3; 2]> {
            let cords = studio.flesh().parts().iter();
            let cords = cords.filter(|part| part.name.contains("/strap/"));
            cords
                .map(|part| [part.posed.start(), part.posed.end()])
                .collect()
        };
        let before = ends(&studio);
        assert!(!before.is_empty());
        let form = studio
            .solid(studio.handle_named("claw_thumb.1").unwrap())
            .unwrap()
            .1;
        let first = studio.handle_named("middle.1").unwrap();
        assert!(studio.set_solid(first, 1.0, form));
        studio.drop_joint();
        assert!(studio.is_hard(studio.armature.find("middle.0").unwrap()));
        for (a, b) in before.iter().flatten().zip(ends(&studio).iter().flatten()) {
            assert!(a.distance(*b) < 0.05, "from {a} to {b}");
        }

        // It can still be taken by that end, and put on flesh again.
        let cord = studio.armature.straps().iter();
        let mut cord = cord.filter(|strap| strap.ends[1].home.starts_with("middle."));
        let cord = cord.next().expect("one goes to the middle finger").clone();
        let [_, end] = studio.strap_ends(&cord).expect("it ends somewhere");
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.target = end;
        studio.pick_muscle(&cord.name);
        let at = camera.locate(end);
        let grip = studio.muscle_hold(&camera, at, 0.02, false);
        assert!(grip.is_some(), "no handle at {end}");
    }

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
        let done = studio.contents();
        studio.set_finished(Some(index));
        studio.duplicated = None;
        assert_eq!(studio.duplicate_more(&[ring]), Some(1));
        assert!(studio.contents() == done);
        assert_eq!(studio.changes.len(), changes + 2);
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
    #[test]
    fn sculpting_goes_to_one_limb_after_the_other() {
        let mut studio = Creature::demo().studio;
        let find = |studio: &Studio, joint: &str| studio.armature.find(joint).unwrap();
        line_on(&mut studio, "index.2");
        let count = |studio: &Studio, finger: &str| {
            let scars = studio.strokes.iter().flatten();
            let scars = scars.filter(|s| matches!(s.brush(), Some((Brush::Inflate, _))));
            scars
                .filter(|s| s.points()[0][0].bone.starts_with(finger))
                .count()
        };
        let had = ["middle.", "ring."].map(|finger| count(&studio, finger));
        let first = find(&studio, "index.0");
        studio.set_finished(Some(first));
        for joint in ["middle.0", "ring.0"] {
            let joint = find(&studio, joint);
            studio.duplicate_more(&[joint]);
        }
        let has = ["middle.", "ring."].map(|finger| count(&studio, finger));
        assert!(has[0] > had[0] && has[1] > had[1], "{has:?} {had:?}");
    }

    #[test]
    fn sculpting_on_a_muscled_leg_goes_to_legs_with_and_without_muscles() {
        let leg = |name: &str, at: usize, size: f32, more: &str| {
            let [a, b, c, d] = [0.13, 0.42, 0.62, 0.075].map(|x| x * size);
            format!(
                "bone {name} {{ parent = trunk.points[{at}]
                points = [({a}, 0, 0), ({b}, {}, 0), ({c}, {}, 0)]
                radius = [{d}, {}, {}]
                {more} }}\n",
                0.16 * size,
                -0.38 * size,
                0.055 * size,
                0.03 * size,
            )
        };
        let text = format!(
            "creature bug {{ anatomy {{
            bone trunk {{ points = [(0, 0, 0.45), (0, 0.03, 0), (0, 0, -0.5)]
            radius = [0.13, 0.16, 0.12] }}
            {}{}{} }} }}",
            leg("front", 0, 1.0, "muscle = [1.5, 1.3]"),
            leg("mid", 1, 0.75, ""),
            leg("back", 2, 1.25, "muscle = [1.2, 1.1]"),
        );
        let path = std::env::temp_dir().join(format!("muscled-{}.flesh", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        for bone in ["front.0.3", "front.1", "front.1.3", "front.2"] {
            line_on(&mut studio, bone);
        }
        let first = studio.armature.find("front.0").unwrap();
        studio.set_finished(Some(first));
        for joint in ["mid.0", "back.0"] {
            let joint = studio.armature.find(joint).unwrap();
            assert!(studio.duplicate_more(&[joint]).is_some());
        }
        // Where the middle of each line is on a leg, counted in the size of the leg.
        let rest = studio.armature.compile().unwrap();
        let middles = |leg: &str, start: Vec3, size: f32| -> Vec<Vec3> {
            let scars = studio.strokes.iter().flatten();
            let on = scars.filter(|scar| {
                let middle = &scar.points()[scar.points().len() / 2];
                middle.iter().any(|holder| holder.bone.starts_with(leg))
            });
            on.map(|scar| {
                let places = scar.places(&rest);
                (places[places.len() / 2].unwrap() - start) / size
            })
            .collect()
        };
        let own = middles("front.", Vec3::new(0.0, 0.0, 0.45), 1.0);
        assert_eq!(own.len(), 4);
        for (leg, start, size) in [
            ("mid.", Vec3::new(0.0, 0.03, 0.0), 0.75),
            ("back.", Vec3::new(0.0, 0.0, -0.5), 1.25),
        ] {
            let there = middles(leg, start, size);
            assert_eq!(there.len(), 4, "{leg} {there:?} {own:?}");
            for (a, b) in own.iter().zip(&there) {
                assert!(a.distance(*b) < 0.03, "{leg} {a} {b}");
            }
        }
    }

    #[test]
    fn each_finger_keeps_its_own_touches_when_the_first_gets_better() {
        let mut studio = Creature::demo().studio;
        let find = |studio: &Studio, joint: &str| studio.armature.find(joint).unwrap();
        let tone =
            |studio: &Studio, joint: &str| studio.armature.joint_at_rest(find(studio, joint)).tone;
        let set_tone = |studio: &mut Studio, joint: &str, tone: f32| {
            let handle = studio.handle_named(joint).unwrap();
            assert!(studio.set_tone(handle, tone));
            studio.drop_joint();
        };
        let copy = |studio: &mut Studio, starts_over: bool| {
            studio.set_finished(Some(find(studio, "index.0")));
            if starts_over {
                studio.set_starts_over(true);
            }
            let onto = ["middle.0", "ring.0"].map(|joint| find(studio, joint));
            assert_eq!(studio.duplicate_more(&onto), Some(2));
            studio.finish_clay();
        };
        assert_eq!(studio.starts_over(), None);
        set_tone(&mut studio, "index.2", 0.5);
        line_on(&mut studio, "index.2");
        copy(&mut studio, false);
        assert_eq!(studio.starts_over(), Some(false));
        assert!((tone(&studio, "ring.2") - 0.5).abs() < 2e-3);
        let copied = front(&studio, "ring.2");
        // How many lines there are on a finger, copied and its own.
        let lines = |studio: &Studio, finger: &str| {
            let scars = studio.strokes.iter().flatten();
            let scars = scars.filter(|scar| {
                let is_line = matches!(scar.brush(), Some((Brush::Inflate, _)));
                is_line && scar.points()[0][0].bone.starts_with(finger)
            });
            let (copied, own): (Vec<_>, Vec<_>) = scars.partition(|scar| scar.slider().is_some());
            [copied.len(), own.len()]
        };
        let [copies, had] = lines(&studio, "ring.");
        assert!(copies > 0);

        // The ring finger gets a little more unique.
        set_tone(&mut studio, "ring.2", 0.7);
        line_on(&mut studio, "ring.2");
        studio.finish_clay();
        let own = front(&studio, "ring.2");
        assert!(own > copied + 0.02, "{own} {copied}");

        // The first one loses its line and gets another tone.
        set_tone(&mut studio, "index.2", 0.6);
        let index = |scar: &Scar| {
            let is_ours = matches!(scar.brush(), Some((Brush::Inflate, _)));
            is_ours && scar.points()[0][0].bone.starts_with("index.")
        };
        for stroke in &mut studio.strokes {
            stroke.retain(|scar| !index(scar));
        }
        studio.repose();
        let changed = studio.contents();
        copy(&mut studio, false);
        assert!((tone(&studio, "ring.2") - 0.8).abs() < 3e-3);
        assert!((tone(&studio, "middle.2") - 0.6).abs() < 3e-3);
        // Its copies are gone, and the own one is still there.
        assert_eq!(lines(&studio, "ring."), [0, had + 1]);
        assert!(front(&studio, "ring.2") < own - 0.01);
        studio.undo();
        assert!(studio.contents() == changed);
        studio.redo();

        copy(&mut studio, true);
        assert!((tone(&studio, "ring.2") - 0.6).abs() < 3e-3);
        assert_eq!(lines(&studio, "ring."), [0, 0]);
        studio.undo();
        studio.undo();
        assert!(studio.contents() == changed);
    }
}
