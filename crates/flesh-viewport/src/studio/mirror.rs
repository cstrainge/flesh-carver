//! Doing on one side of the body what is done on the other.
//!
//! Both sides are there for real, and either can be changed alone while the mirror is
//! off. While it is on, what a tool did on one side is done again on the other, by as
//! much as it changed there. A lopsided creature stays lopsided that way.

use std::{ops::Range, sync::Arc};

use flesh_creature::{Called, Document, lone};
use flesh_kernel::{
    Armature, Field, JointId, Plate, Pose, Quat, Scar, Side, Strand, Tie, Vec2, Vec3, mirrored,
    mirrored_turn, twin_name,
};

use super::{Body, Change, Studio, own_points};

/// How far a limb has glided, as seen in the mirror. Around the body it goes the other way.
fn mirrored_glide(by: Vec2) -> Vec2 {
    Vec2::new(by.x, -by.y)
}

impl Studio {
    /// Whether what is done on one side of the body happens on the other too.
    pub fn is_mirrored(&self) -> bool {
        self.mirror
    }

    /// The demo arm has no other side, and no file to keep one in.
    pub fn can_mirror(&self) -> bool {
        self.document.is_some()
    }

    /// Turns the mirror on or off. That is saved with the creature.
    pub fn set_mirror(&mut self, on: bool) {
        let is_on = on && self.can_mirror();
        let before = std::mem::replace(&mut self.mirror, is_on);
        if self.mirror != before {
            self.undo.lose_mark();
        }
    }

    /// The same as one step to undo, because it is saved like any other.
    pub fn turn_mirror(&mut self, on: bool) {
        let is_on = on && self.can_mirror();
        let before = std::mem::replace(&mut self.mirror, is_on);
        if self.mirror != before {
            self.did(Change::Mirror(before));
        }
    }

    /// Whether a joint, a plate or a strung muscle has no twin, but could get one.
    pub fn can_copy_across(&self, name: &str) -> bool {
        self.document.is_some() && lone(&self.armature, name).is_some()
    }

    /// Gives a joint, a plate or a strung muscle a twin: its limb and all that is on it are made again on
    /// the other side, scars and pose too. Works with the mirror off as well.
    ///
    /// The parts get new names, because only their names pair them up. Returns the new
    /// name of this one, or `None` if something in the creature keeps it from being
    /// copied.
    pub fn copy_across(&mut self, name: &str) -> Option<String> {
        let part = lone(&self.armature, name)?;
        let mut straps = self.armature.straps().iter();
        let side = match (self.plate_named(&part), straps.find(|s| *s.name == *part)) {
            (Some(plate), _) => self.side_of(plate),
            (None, Some(strap)) => strap.side(&self.armature),
            (None, None) => self.side_of_limb(&part),
        };
        let before = self.body();
        let document = self.document.as_mut()?;
        let Some(named) = document.copy_across(&part, side) else {
            document.cancel();
            return None;
        };
        let built = document.build();
        let points = own_points(&built);
        let Some(armature) = built.armature else {
            document.cancel();
            return None;
        };
        document.release();
        let new_name = |name: &str| {
            let part = name.split('.').next()?;
            Some(format!("{}{}", named.get(part)?, &name[part.len()..]))
        };

        let mut pose = self.pose.carried(&before.armature, &armature);
        for (joint, _) in before.armature.joints(&self.pose) {
            let turn = self.pose.rotation(joint);
            let Some(name) = new_name(before.armature.name(joint)) else {
                continue;
            };
            let twin = twin_name(&name).and_then(|twin| armature.find(&twin));
            let by = self.pose.glided(joint);
            if let (Some(joint), Some(twin)) = (armature.find(&name), twin)
                && (turn != Quat::IDENTITY || by != Vec2::ZERO)
            {
                pose.glide(joint, by).glide(twin, mirrored_glide(by));
                pose.bend(joint, turn).bend(twin, mirrored_turn(turn));
            }
            if let (Some(renamed), Some(twin)) = (armature.find(&name), twin) {
                for copy in [renamed, twin] {
                    pose.stretch(copy, self.pose.stretched(joint))
                        .set_broken(copy, self.pose.is_broken(joint))
                        .set_pin(copy, self.pose.is_pinned(joint));
                }
            }
        }
        let pose = std::mem::replace(&mut self.pose, pose);
        let change = Change::Bones(before, pose, self.strokes.clone());
        self.did(change);
        for picked in [&mut self.picked, &mut self.picked_strap] {
            if let Some(name) = picked.as_deref().and_then(new_name) {
                *picked = Some(name.into());
            }
        }
        self.set_body(Body { armature, points });
        self.repose();

        for i in 0..self.strokes.len() {
            let mut touched = false;
            let mut scars = self.strokes[i].clone();
            for scar in &mut scars {
                let mut points = scar.points().to_vec();
                for anchor in points.iter_mut().flatten() {
                    if let Some(name) = new_name(&anchor.bone) {
                        anchor.bone = name.into();
                        touched = true;
                    }
                }
                *scar = scar.with_points(points);
            }
            if touched {
                if are_twins(&scars) {
                    scars.truncate(scars.len() / 2);
                }
                let twins = self.twins_of(&scars);
                scars.extend(twins);
                self.strokes[i] = scars;
            }
        }
        self.repose();
        Some(new_name(name).unwrap_or_else(|| name.to_owned()))
    }

    /// The side of the body that most of a limb is on.
    fn side_of_limb(&self, limb: &str) -> Side {
        let joints = self.armature.joints(&Pose::default()).into_iter();
        let on_it = joints.filter(|(joint, _)| {
            let name = self.armature.name(*joint);
            name.split('.').next() == Some(limb)
        });
        let aside: f32 = on_it.map(|(_, at)| at.x - self.armature.middle()).sum();
        Side::at(aside)
    }

    /// The part on the other side that goes along with this one. `None` if the mirror is
    /// off or the part is in the middle.
    pub(crate) fn other(&self, name: &str) -> Option<Arc<str>> {
        let twin = self.armature.twin(name).filter(|_| self.mirror)?;
        (*twin != *name).then_some(twin)
    }

    /// The string on the other side that goes along with this one, if the mirror is on.
    pub fn other_string(&self, name: &str) -> Option<Arc<str>> {
        let twin = twin_name(name).filter(|_| self.mirror)?;
        let mut ties = self.armature.ties().iter();
        ties.find(|tie| *tie.name == *twin)
            .map(|tie| tie.name.clone())
    }

    /// Turns the other side by as much as this one has turned since `before`.
    pub(super) fn mirror_pose(&mut self, before: &Pose) {
        if !self.mirror {
            return;
        }
        let mut pose = self.pose.clone();
        // Looking for twins takes long with hundreds of joints, and most have not moved.
        let joints = self.armature.joints(before);
        for &(joint, _) in &joints {
            if self.pose.rotation(joint) == before.rotation(joint) {
                continue;
            }
            let turn = self.pose.rotation(joint) * before.rotation(joint).inverse();
            let twin = self.other(self.armature.name(joint));
            if let Some(twin) = twin.and_then(|twin| self.armature.find(&twin))
                && !self.armature.is_locked(twin)
            {
                let turned = mirrored_turn(turn) * before.rotation(twin);
                pose.bend(twin, turned.normalize());
            }
        }
        for &(joint, _) in &joints {
            let by = self.pose.glided(joint) - before.glided(joint);
            if by == Vec2::ZERO {
                continue;
            }
            let twin = self.other(self.armature.name(joint));
            if let Some(twin) = twin.and_then(|twin| self.armature.find(&twin)) {
                pose.glide(twin, before.glided(twin) + mirrored_glide(by));
            }
        }
        for &(joint, _) in &joints {
            let [now, then] = [&self.pose, before].map(|pose| pose.stretched(joint));
            if now == then && self.pose.is_broken(joint) == before.is_broken(joint) {
                continue;
            }
            let twin = self.other(self.armature.name(joint));
            let Some(twin) = twin.and_then(|twin| self.armature.find(&twin)) else {
                continue;
            };
            if now != then {
                pose.stretch(twin, before.stretched(twin) * now / then);
            }
            if self.pose.is_broken(joint) != before.is_broken(joint) {
                pose.set_broken(twin, self.pose.is_broken(joint));
            }
        }
        self.pose = pose;
    }

    /// What to call a new plate, and the one to put on the other side with it.
    pub(super) fn plate_and_twin(&self, plate: &Plate) -> (Called<'static>, Option<Plate>) {
        let twin = plate.twin(&self.armature).filter(|_| self.mirror);
        let called = match Side::of(&plate.home) {
            _ if twin.is_none() => Called::Alone,
            Some(side) => Called::On(side),
            None => Called::On(self.side_of(plate)),
        };
        (called, twin)
    }

    /// What becomes of the plate on the other side when one changes into `plate`. It
    /// looks the same, and only goes elsewhere or gets another outline if this one did.
    pub(super) fn twin_of_changed(&self, plate: &Plate) -> Option<Plate> {
        let name = self.other(&plate.name)?;
        let (old, twin) = (self.plate_named(&plate.name)?, self.plate_named(&name)?);
        let seat = |plate: &Plate| {
            let outline = plate.outline.clone();
            (plate.home.clone(), plate.along, outline, plate.lift)
        };
        let moved = (seat(plate) != seat(old)).then(|| plate.twin(&self.armature));
        let (home, along, outline, lift) = seat(moved.flatten().as_ref().unwrap_or(twin));
        Some(Plate {
            name,
            home,
            along,
            outline,
            lift,
            ..plate.clone()
        })
    }

    /// The side of the body that a plate on a bone in the middle is on.
    pub(super) fn side_of(&self, plate: &Plate) -> Side {
        let middle = self.armature.middle();
        let off = self.flesh().part(&plate.home).map_or(0.0, |part| {
            let sides = plate.outline.iter().map(|corner| corner.x);
            let aside = Vec3::X * sides.sum::<f32>().signum();
            let coords = flesh_kernel::Coords {
                t: plate.along,
                direction: aside,
                height: 0.0,
            };
            part.rest.point(coords).x - middle
        });
        Side::at(off)
    }

    /// The scars of a stroke for the other side. None if the mirror is off, or if the
    /// stroke runs along the middle, where its twin would only lie on top of it.
    pub(super) fn twin_scars(&self, stroke: &[Scar]) -> Vec<Scar> {
        if !self.mirror {
            return Vec::new();
        }
        self.twins_of(stroke)
    }

    fn twins_of(&self, stroke: &[Scar]) -> Vec<Scar> {
        let twins = stroke.iter().filter_map(|scar| {
            let twin = scar.twin(&self.armature)?;
            // Paint on top of the same paint changes nothing.
            let is_needed = match scar.brush() {
                Some((brush, _)) if brush.grows() => !is_same_run(self.flesh(), scar, &twin),
                _ => scar.mask().is_some() || !lies_on(self.flesh(), scar, &twin),
            };
            is_needed.then_some(twin)
        });
        twins.collect()
    }

    /// Shows on the other side what is being drawn.
    pub(super) fn reflect(&mut self, stroke: &[Scar]) {
        let twins = self.twin_scars(stroke);
        self.reflection = self.trace(&twins);
    }

    pub(super) fn reflection(&self) -> &[Strand] {
        &self.reflection
    }

    /// The scars of a stroke that go when one of them is wiped off: all, or with the
    /// mirror off, those on the same side.
    pub(super) fn wiped(&self, stroke: usize, scar: usize) -> Range<usize> {
        let scars = &self.strokes[stroke];
        let half = scars.len() / 2;
        match are_twins(scars) && !self.mirror {
            true if scar < half => 0..half,
            true => half..scars.len(),
            false => 0..scars.len(),
        }
    }

    /// Whether a stroke is on both sides, or along the middle.
    pub(super) fn is_even(&self, stroke: &[Scar]) -> bool {
        are_twins(stroke) || self.twins_of(stroke).is_empty()
    }

    /// The scars of a stroke that are on the same side as one of them.
    pub(super) fn half_of(&self, stroke: usize, scar: usize) -> Range<usize> {
        let scars = &self.strokes[stroke];
        let half = scars.len() / 2;
        match are_twins(scars) {
            true if scar < half => 0..half,
            true => half..scars.len(),
            false => 0..scars.len(),
        }
    }

    /// The scars of a stroke on each side, or all of them if it is only on one.
    pub(super) fn halves(&self, stroke: &[Scar]) -> Vec<Range<usize>> {
        let half = stroke.len() / 2;
        match are_twins(stroke) {
            true => vec![0..half, half..stroke.len()],
            false => std::iter::once(0..stroke.len()).collect(),
        }
    }

    /// Where a new string goes, with the one for the other side.
    pub(super) fn tie_and_twin(&self, mut tie: Tie) -> (Tie, Called<'static>, Option<Tie>) {
        if !self.mirror {
            return (tie, Called::Alone, None);
        }
        if self.beats().iter().any(|beat| beat.name == tie.from) {
            // One heart beats for both sides.
            let ties = self.armature.ties().iter();
            let old = ties.filter(|old| old.from == tie.from);
            let old: Vec<_> = old.flat_map(|old| &old.to).collect();
            let mut to = self.armature.both_sides(&tie.to);
            to.retain(|to| !old.contains(&to));
            tie.to = to;
            return (tie, Called::Alone, None);
        }
        let twin = self.armature.twin_tie(&tie);
        let names = tie.to.iter().chain([&tie.from]);
        let side = names.filter_map(|name| Side::of(name)).next();
        match (side, twin) {
            (Some(side), Some(twin)) => (tie, Called::On(side), Some(twin)),
            _ => (tie, Called::Alone, None),
        }
    }

    /// The string on the other side, after this one has changed.
    pub(super) fn retied(&self, tie: &Tie) -> Option<Tie> {
        if !self.mirror {
            return None;
        }
        let find = |name: &str| self.armature.ties().iter().find(|tie| *tie.name == *name);
        let old = find(&tie.name)?;
        let twin = find(&twin_name(&tie.name)?)?;
        let mut twin = Tie {
            pull: tie.pull,
            ripple: tie.ripple,
            ..twin.clone()
        };
        if tie.lesson != old.lesson {
            twin.lesson = self.armature.twin_tie(tie)?.lesson;
        }
        Some(twin)
    }
}

/// Whether two scars are so close that they look like one.
/// Whether two locks of hair go the same way.
/// Where a lock of hair runs, or each feather of a row.
pub(super) fn shape_of(flesh: &Field, scar: &Scar) -> Vec<Vec3> {
    if scar.row().is_none() {
        return scar.run(flesh);
    }
    let feathers = scar.plumes(flesh).into_iter();
    feathers
        .flat_map(|feather| [feather.root, feather.root + feather.quill.way])
        .collect()
}

pub(super) fn is_same_run(flesh: &Field, a: &Scar, b: &Scar) -> bool {
    let [a_run, b_run] = [a, b].map(|lock| shape_of(flesh, lock));
    let mut both = a_run.iter().zip(&b_run);
    a_run.len() == b_run.len() && both.all(|(p, q)| p.distance(*q) < a.width())
}

/// Whether both halves of a stroke touch the same clay. What they do then depends on which of
/// them does what first.
pub(super) fn do_halves_meet(flesh: &Field, stroke: &[Scar]) -> bool {
    let (one, other) = stroke.split_at(stroke.len() / 2);
    let others: Vec<_> = other.iter().map(|scar| scar.strand(flesh)).collect();
    one.iter().any(|scar| {
        // Some brushes look further than they are wide.
        let reach = 4.0 * scar.width();
        let strand = scar.strand(flesh);
        let mut points = others.iter().flat_map(|other| other.points());
        points.any(|b| {
            let mut points = strand.points().iter();
            points.any(|a| a.position.distance(b.position) < reach)
        })
    })
}

/// The same stroke with its other side first, which is how the clay knows one whose sides were
/// done bit by bit in turns.
pub(super) fn in_turns(stroke: &[Scar]) -> Vec<Scar> {
    let mut stroke = stroke.to_vec();
    let half = stroke.len() / 2;
    stroke.rotate_left(half);
    stroke
}

fn lies_on(flesh: &Field, a: &Scar, b: &Scar) -> bool {
    let [a_strand, b_strand] = [a, b].map(|scar| scar.strand(flesh));
    let near = |point: Vec3| {
        let points = b_strand.points().iter();
        let gaps = points.map(|other| other.position.distance(point));
        gaps.fold(f32::INFINITY, f32::min) < a.width()
    };
    a_strand.points().iter().all(|point| near(point.position))
}

/// Whether the second half of a stroke is the first on the other side.
fn are_twins(stroke: &[Scar]) -> bool {
    let (one, other) = stroke.split_at(stroke.len() / 2);
    !one.is_empty() && one.len() == other.len() && one.iter().zip(other).all(|(a, b)| is_twin(a, b))
}

/// Whether two scars are in the same place on either side.
fn is_twin(a: &Scar, b: &Scar) -> bool {
    let ends = |scar: &Scar| {
        let anchor = |point: &Vec<flesh_kernel::Anchor>| point.first().cloned();
        let points = scar.points();
        [
            points.first().and_then(anchor),
            points.last().and_then(anchor),
        ]
    };
    ends(a).into_iter().zip(ends(b)).all(|ends| {
        let (Some(a), Some(b)) = ends else {
            return false;
        };
        let bone = twin_name(&a.bone);
        bone.as_deref().unwrap_or(&a.bone) == &*b.bone
            && (a.coords.t - b.coords.t).abs() < 1e-3
            && mirrored(a.coords.direction).distance(b.coords.direction) < 1e-2
    })
}

/// Where a joint in the middle goes when it is pulled to `to`, if it is to stay in the
/// middle.
pub(super) fn held_in_middle(body: &Armature, pose: &Pose, joint: JointId, to: Vec3) -> Vec3 {
    let at_rest = body.rest_position(pose, joint, to);
    let off = body.joint_at_rest(joint).position.x - at_rest.x;
    // The way in the pose that is sideways at rest.
    let aside = Vec3::AXES.map(|axis| {
        let step = body.rest_position(pose, joint, to + axis) - at_rest;
        step.x
    });
    to + Vec3::from_array(aside) * off
}

/// Pulls the twin of a joint that has been pulled, and makes it as thick if `radius` is
/// given. Returns whether anything changed.
pub(super) fn stretch_twin(
    document: &mut Document,
    [before, after]: [&Armature; 2],
    joint: JointId,
    radius: Option<f32>,
    limb: bool,
) -> bool {
    let name = before.name(joint);
    let Some(twin) = before.twin(name).filter(|twin| **twin != *name) else {
        return false;
    };
    let (Some(from), Some(landed)) = (before.find(&twin), after.find(name)) else {
        return false;
    };
    let at_rest = |body: &Armature, joint| body.joint_at_rest(joint).position;
    let by = mirrored(at_rest(after, landed) - at_rest(before, joint));
    let to = at_rest(before, from) + by;
    document.also(|document| {
        let moved = document.drag(&twin, to, limb);
        let thicker = radius.is_some_and(|radius| document.set_radius(&twin, radius));
        moved || thicker
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::studio::fan::Halves;
    use crate::{OrbitCamera, Tool};
    use flesh_kernel::{Follow, HeadMap};
    use std::path::PathBuf;

    const REACH: f32 = 0.014;

    /// A new ball of clay with the mirror on, seen straight from the front.
    pub(in crate::studio) fn ball(name: &str) -> (Studio, OrbitCamera, PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        assert!(!path.exists());
        assert!(studio.find_pieces().is_empty());
        assert!(studio.set_piece("hand"));
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.zoom(-1.5);
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera, path)
    }

    pub(in crate::studio) fn clean_up(path: PathBuf) {
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    pub(in crate::studio) fn at(studio: &Studio, joint: &str) -> Vec3 {
        let handle = studio.handle_named(joint);
        studio.handles()[handle.unwrap_or_else(|| panic!("no {joint}"))].position
    }

    fn pull(studio: &mut Studio, camera: &OrbitCamera, from: [f32; 2], by: [f32; 2]) {
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let ray = camera.ray(from[0] + by[0] * t, from[1] + by[1] * t);
            studio.pull(camera.eye(), ray, Follow::Limb);
        }
    }

    /// Uses a tool on a joint.
    fn haul(studio: &mut Studio, camera: &OrbitCamera, joint: &str, by: [f32; 2], tool: Tool) {
        let from = camera.locate(at(studio, joint));
        let handle = studio.handle_named(joint).unwrap();
        studio.grab(handle, camera, camera.ray(from[0], from[1]), tool);
        pull(studio, camera, from, by);
        studio.drop_joint();
    }

    /// Pulls an arm with an elbow out of the left side of the ball.
    pub(in crate::studio) fn grow_arm(studio: &mut Studio, camera: &OrbitCamera) {
        let from = camera.locate(Vec3::X * 0.1);
        assert!(studio.grab_flesh(camera, camera.ray(from[0], from[1])));
        pull(studio, camera, from, [0.12, 0.05]);
        studio.plant();
        let elbow = camera.locate(at(studio, "limb_left.1"));
        pull(studio, camera, elbow, [0.14, -0.06]);
        studio.drop_joint();
    }

    pub(in crate::studio) fn assert_even(studio: &Studio) {
        for handle in studio.handles() {
            let name = studio.armature.name(handle.joint);
            let twin = studio.armature.twin(name);
            let twin = at(studio, &twin.unwrap_or_else(|| panic!("{name} is alone")));
            let gap = mirrored(handle.position).distance(twin);
            assert!(gap < 4e-4, "{name} is {gap} off");
        }
        // What can be seen of it, from all around.
        let flesh = studio.flesh();
        let (center, radius) = flesh.bounding_sphere();
        let mut seen = 0;
        for i in 0..400 {
            let up = i as f32 / 200.0 - 1.0;
            let way = Quat::from_rotation_y(i as f32 * 2.4) * Vec3::X * (1.0 - up * up).sqrt();
            let from = center + (way + Vec3::Y * up) * 2.0 * radius;
            let ray = (center * Vec3::Y - from + Vec3::X * 0.05).normalize();
            let hits = [(from, ray), (mirrored(from), mirrored(ray))];
            let [a, b] = hits.map(|(from, ray)| flesh.raycast(from, ray));
            if let (Some(a), Some(b)) = (a, b) {
                let off = flesh.distance(mirrored(a)).value.abs();
                // Where ribs crowd together, it matters a little in which order they melt.
                assert!(off < 2.5e-3, "{off} at {a}, {b}");
                seen += 1;
            }
        }
        assert!(seen > 50, "{seen}");
    }

    fn reopened(path: &std::path::Path) -> Studio {
        Studio::open(Document::open(path).unwrap()).unwrap()
    }

    fn look(studio: &Studio) -> (Vec<Vec3>, usize, String) {
        let handles = studio.handles().iter().map(|handle| handle.position);
        let [text, _] = studio.contents().unwrap();
        (handles.collect(), studio.scars().points().len(), text)
    }

    #[test]
    fn limbs_grow_stretch_and_move_on_both_sides() {
        let (mut studio, camera, path) = ball("mirror-limbs");
        grow_arm(&mut studio, &camera);
        assert_eq!(studio.handles().len(), 7);
        assert_even(&studio);
        let mut history = vec![look(&studio)];

        haul(
            &mut studio,
            &camera,
            "limb_left.1",
            [0.02, 0.06],
            Tool::Stretch,
        );
        assert_even(&studio);
        history.push(look(&studio));
        haul(
            &mut studio,
            &camera,
            "limb_right.2",
            [0.05, 0.1],
            Tool::Pose,
        );
        assert!(studio.is_posed());
        assert_even(&studio);
        history.push(look(&studio));
        // And in that pose.
        haul(
            &mut studio,
            &camera,
            "limb_right.1",
            [-0.03, 0.02],
            Tool::Stretch,
        );
        assert_even(&studio);
        history.push(look(&studio));
        let elbow = studio.handle_named("limb_right.1").unwrap();
        studio.set_thickness(elbow, 0.08);
        studio.drop_joint();
        assert!(studio.set_tone(elbow, 0.8));
        studio.drop_joint();
        assert_even(&studio);
        let twin = studio.handle_named("limb_left.1").unwrap();
        assert!((studio.thickness(twin) - 0.08).abs() < 1e-3);
        assert_eq!(studio.tone(twin), 0.8);
        assert!(studio.set_crease(elbow, 0.6, false));
        studio.drop_joint();
        assert_eq!(
            [elbow, twin].map(|h| studio.crease(h, false)),
            [Some(0.6); 2]
        );
        assert_even(&studio);
        for loose in [0.3, 0.9] {
            assert!(studio.set_loose(elbow, loose));
        }
        studio.drop_joint();
        studio.save().unwrap();
        for studio in [&studio, &reopened(&path)] {
            assert_eq!([elbow, twin].map(|h| studio.loose(h)), [0.9; 2]);
        }
        studio.undo();
        assert_eq!(studio.loose(twin), 0.0);

        // Fat in one place goes on the same place of the other side, and nowhere else.
        let [from, to] = ["limb_right.1", "limb_right.2"].map(|name| {
            let handle = studio.handle_named(name).unwrap();
            studio.handles()[handle].position
        });
        let at = camera.locate(from.midpoint(to));
        studio.fatten_spot(true);
        assert!(studio.press_fat(&camera, camera.ray(at[0], at[1])));
        for by in [0.4, 0.05] {
            assert!(studio.pull_fat(camera.eye(), camera.ray(at[0] + by, at[1] + by)));
        }
        studio.release_fat();
        assert_even(&studio);
        let fat = |name: &str| {
            let joint = studio.armature.find(name).unwrap();
            studio.armature.joint_at_rest(joint).fat
        };
        assert!(fat("limb_right.1") > 0.1 && fat("limb_right.2") > 0.1);
        assert_eq!(fat("limb_right.1"), fat("limb_left.1"));
        assert_eq!([fat("limb_right.0"), fat("body.0"), studio.fat()], [0.0; 3]);
        for _ in 0..4 {
            studio.undo();
        }

        // Every step was one step.
        for past in history.iter().rev().skip(1) {
            studio.undo();
            assert!(look(&studio) == *past);
        }
        for next in &history[1..] {
            studio.redo();
            assert!(look(&studio) == *next);
        }
        studio.save().unwrap();
        let again = reopened(&path);
        assert!(again.is_mirrored());
        assert_even(&again);

        let hand = studio.handle_named("limb_right.2").unwrap();
        assert_eq!(studio.beyond(hand).len(), 2);
        assert!(studio.delete(hand));
        assert_eq!(studio.handles().len(), 5);
        assert_even(&studio);
        studio.undo();
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn what_starts_in_the_middle_stays_there() {
        let (mut studio, camera, path) = ball("mirror-middle");
        let from = camera.locate(Vec3::new(0.01, 0.1, 0.0));
        assert!(studio.grab_flesh(&camera, camera.ray(from[0], from[1])));
        pull(&mut studio, &camera, from, [0.01, 0.15]);
        studio.drop_joint();
        assert_eq!(studio.handles().len(), 2 + 1);
        assert_eq!(at(&studio, "limb.1").x, 0.0);
        haul(&mut studio, &camera, "limb.1", [0.1, 0.05], Tool::Grow);
        haul(&mut studio, &camera, "limb.1", [0.1, 0.05], Tool::Stretch);
        assert!(at(&studio, "limb.1").x.abs() < 1e-4);
        // Horns come out of the neck in pairs.
        let neck = camera.locate(at(&studio, "limb.1"));
        assert!(studio.grab_flesh(&camera, camera.ray(neck[0], neck[1] - 0.02)));
        pull(&mut studio, &camera, neck, [-0.15, 0.1]);
        studio.drop_joint();
        assert!(studio.handle_named("limb2_right.1").is_some());
        assert!(at(&studio, "limb2_right.1").x < 0.0);
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn legs_come_in_pairs_from_the_side_too() {
        let (mut studio, mut camera, path) = ball("mirror-side");
        camera.yaw = std::f32::consts::FRAC_PI_2;
        let middle = camera.locate(Vec3::ZERO);
        // On the marker, and beside it.
        haul(&mut studio, &camera, "body.0", [0.0, -0.3], Tool::Grow);
        let count = studio.handles().len();
        assert!(studio.handle_named("limb_left.1").is_some());
        assert!(at(&studio, "limb_left.1").x > 0.03);
        assert_even(&studio);
        let from = [middle[0] + 0.02, middle[1] + 0.03];
        assert!(studio.grab_flesh(&camera, camera.ray(from[0], from[1])));
        pull(&mut studio, &camera, from, [0.3, 0.05]);
        studio.drop_joint();
        assert_eq!(studio.handles().len(), count + 4);
        assert_even(&studio);
        // A tail comes out of the edge.
        let edge = (0..).map(|i| [middle[0] - 0.002 * i as f32, middle[1]]);
        let hits = |at: &[f32; 2]| {
            let ray = camera.ray(at[0], at[1]);
            studio.flesh().raycast(camera.eye(), ray).is_some()
        };
        let [edge, _] = edge.take_while(hits).last().unwrap();
        let from = [edge + 0.004, middle[1]];
        assert!(studio.grab_flesh(&camera, camera.ray(from[0], from[1])));
        pull(&mut studio, &camera, from, [-0.2, 0.0]);
        studio.drop_joint();
        assert_eq!(studio.handles().len(), count + 6);
        assert!(at(&studio, "limb3.1").x.abs() < 1e-4);
        clean_up(path);
    }

    #[test]
    fn one_side_can_be_changed_alone() {
        let (mut studio, camera, path) = ball("mirror-lopsided");
        grow_arm(&mut studio, &camera);
        studio.set_mirror(false);
        studio.save().unwrap();
        assert!(!reopened(&path).is_mirrored());
        let other = at(&studio, "limb_right.2");
        haul(
            &mut studio,
            &camera,
            "limb_left.2",
            [0.1, 0.0],
            Tool::Stretch,
        );
        assert_eq!(at(&studio, "limb_right.2"), other);
        // The difference stays when both go on together.
        let gap =
            |studio: &Studio| mirrored(at(studio, "limb_left.2")) - at(studio, "limb_right.2");
        let before = gap(&studio);
        studio.set_mirror(true);
        haul(
            &mut studio,
            &camera,
            "limb_right.2",
            [0.0, 0.08],
            Tool::Stretch,
        );
        assert!(gap(&studio).distance(before) < 4e-4);
        assert!(at(&studio, "limb_right.2").distance(other) > 0.05);

        // A new limb never pairs up with one that was left behind.
        studio.set_mirror(false);
        let shoulder = studio.handle_named("limb_right.1").unwrap();
        assert!(studio.delete(shoulder));
        studio.set_mirror(true);
        haul(
            &mut studio,
            &camera,
            "limb_left.2",
            [0.0, 0.05],
            Tool::Stretch,
        );
        let from = camera.locate(Vec3::new(-0.1, -0.05, 0.0));
        assert!(studio.grab_flesh(&camera, camera.ray(from[0], from[1])));
        pull(&mut studio, &camera, from, [-0.1, -0.15]);
        studio.drop_joint();
        assert!(studio.handle_named("limb2_left.1").is_some());
        clean_up(path);
    }

    fn arm_muscle(studio: &mut Studio, camera: &OrbitCamera) {
        let ends = ["limb_left.1", "limb_left.2"].map(|name| at(studio, name));
        let [x, y] = camera.locate(ends[0].midpoint(ends[1]));
        assert!(studio.press_muscle(camera, camera.ray(x, y)));
        studio.pull_muscle(camera.eye(), camera.ray(x, y + 0.03));
        studio.release_muscle();
    }

    fn scar(studio: &mut Studio, camera: &OrbitCamera, from: Vec3, to: Vec3) {
        let [a, b] = [from, to].map(|p| camera.locate(p));
        let ray = |t: f32| camera.ray(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
        assert!(studio.press(camera.eye(), ray(0.0)));
        (1..=100).for_each(|i| studio.drag(camera.eye(), ray(i as f32 / 100.0)));
        studio.release();
    }

    fn assert_scars_even(studio: &Studio) {
        let points = studio.scars().points();
        assert!(!points.is_empty());
        for point in points {
            let gaps = points
                .iter()
                .map(|other| other.position.distance(mirrored(point.position)));
            let gap = gaps.fold(f32::INFINITY, f32::min);
            // Well under the width of the scar, which is 7 mm or more.
            assert!(gap < 2e-3, "{gap}");
        }
    }

    #[test]
    fn scars_and_muscles_come_in_pairs() {
        let (mut studio, camera, path) = ball("mirror-scars");
        grow_arm(&mut studio, &camera);
        let [a, b] = ["limb_left.1", "limb_left.2"].map(|name| at(&studio, name));
        scar(&mut studio, &camera, Vec3::X * 0.08, a.lerp(b, 0.7));
        assert_scars_even(&studio);
        arm_muscle(&mut studio, &camera);
        // The thickest place slides on both, and the scars stay where they were.
        let marks = |studio: &Studio| -> Vec<Vec3> {
            studio.scars().points().iter().map(|p| p.position).collect()
        };
        let (marked, end) = (marks(&studio), studio.handle_named("limb_left.2").unwrap());
        let [from, to] = [0.5, 0.25].map(|t| camera.locate(a.lerp(b, t)));
        assert!(studio.bulge_press(end, &camera, from));
        studio.bulge_drag(to);
        studio.release_muscle();
        for name in ["limb_left.2", "limb_right.2"] {
            let points = studio.document.as_ref().unwrap().build().points;
            let point = points.into_iter().find(|p| p.joint == name).unwrap();
            assert!((point.bulge_at.unwrap() - 0.25).abs() < 0.03, "{name}");
        }
        let now = marks(&studio);
        for mark in &now {
            let gaps = marked.iter().map(|old| old.distance(*mark));
            let gap = gaps.fold(f32::INFINITY, f32::min);
            // They lie on the skin, which is higher on the bulge.
            assert!(gap < 0.03, "{gap}");
        }
        assert_even(&studio);
        assert_scars_even(&studio);
        // They stay even on limbs that are raised.
        haul(
            &mut studio,
            &camera,
            "limb_left.2",
            [-0.03, 0.15],
            Tool::Pose,
        );
        assert_scars_even(&studio);
        studio.save().unwrap();
        let again = reopened(&path);
        assert_scars_even(&again);
        assert_eq!(again.strokes.len(), 1);

        // One down the middle is only there once.
        let count = studio.scars().points().len();
        scar(&mut studio, &camera, Vec3::Y * 0.08, Vec3::Y * -0.08);
        assert_eq!(studio.strokes[1].len(), 1);
        studio.undo();
        assert_eq!(studio.scars().points().len(), count);

        // With the mirror off, one side heals.
        let mut studio = again;
        studio.set_mirror(false);
        let points = studio.scars().points();
        let [x, y] = camera.locate(points[points.len() / 4].position);
        let ray = camera.ray(x, y);
        assert!(studio.erase(camera.eye(), ray));
        let kept = studio.scars().points();
        assert!(!kept.is_empty() && kept.iter().all(|point| point.position.x < 0.0));
        studio.undo();
        studio.set_mirror(true);
        assert!(studio.erase(camera.eye(), ray));
        assert!(studio.scars().points().is_empty());
        clean_up(path);
    }

    fn rib(studio: &mut Studio, camera: &OrbitCamera, y: f32) {
        let place = |i: usize| {
            let x = 0.03 + i as f32 * 0.0015;
            camera.locate(Vec3::new(x, y - 0.2 * x, 0.12))
        };
        assert!(studio.plate_draw(camera, place(0)));
        (1..50).for_each(|i| studio.plate_drag(camera, place(i)));
        studio.plate_release();
    }

    fn assert_plates_even(studio: &Studio) {
        for plate in studio.flesh().plates() {
            let twin = studio.armature.twin(&plate.name).unwrap();
            let twin = studio.flesh().plate(&twin).unwrap();
            assert_eq!(plate.path.len(), twin.path.len());
            for (a, b) in plate.path.iter().zip(&twin.path) {
                let [a, b] = [plate.outside(*a), twin.outside(*b)];
                assert!(mirrored(a).distance(b) < 1e-3, "{a} {b}");
            }
        }
    }

    #[test]
    fn ribs_on_both_sides_breathe_together() {
        let (mut studio, camera, path) = ball("mirror-ribs");
        rib(&mut studio, &camera, 0.05);
        rib(&mut studio, &camera, 0.0);
        let names = |studio: &Studio| -> Vec<String> {
            let plates = studio.armature.plates().iter();
            plates.map(|plate| plate.name.to_string()).collect()
        };
        assert_eq!(
            names(&studio),
            ["rod1_left", "rod1_right", "rod2_left", "rod2_right"]
        );
        assert_plates_even(&studio);

        // Push one under and both go, and the skin comes up over both.
        let on_it =
            |studio: &Studio, name: &str| camera.locate(studio.flesh().plate(name).unwrap().origin);
        for name in ["rod1_right", "rod2_left"] {
            let [x, y] = on_it(&studio, name);
            assert!(studio.plate_press(&camera, [x, y]));
            studio.plate_drag(&camera, [x, y - 0.15]);
            studio.plate_release();
        }
        assert!(
            studio
                .armature
                .plates()
                .iter()
                .all(|plate| plate.depth < 0.0)
        );
        assert_plates_even(&studio);
        assert_even(&studio);

        // One pull of a string from a heart across the right side does all four.
        let heart = studio.beats()[0].at;
        assert!(studio.string_pull(&camera, heart, REACH));
        for name in ["rod1_left", "rod2_left"] {
            studio.string_drag(&camera, on_it(&studio, name));
        }
        let end = on_it(&studio, "rod2_left");
        studio.string_release(&camera, end, REACH);
        let ties = studio.armature.ties();
        assert_eq!(ties.len(), 1);
        assert_eq!(ties[0].to.len(), 4);
        studio.rest_beats();
        let rest = studio.flesh().bounding_sphere();
        for seconds in [0.4, 1.0, 1.7] {
            studio.play(0.0, seconds);
            assert_plates_even(&studio);
            assert_even(&studio);
        }
        studio.stop_playing();
        assert_eq!(studio.flesh().bounding_sphere(), rest);

        assert!(studio.plate_delete("rod1_right"));
        assert_eq!(names(&studio), ["rod2_left", "rod2_right"]);
        studio.save().unwrap();
        assert_eq!(names(&reopened(&path)), names(&studio));
        studio.undo();
        assert_eq!(studio.armature.ties()[0].to.len(), 4);
        clean_up(path);
    }

    #[test]
    fn a_limb_from_before_the_mirror_gets_a_twin() {
        let (mut studio, camera, path) = ball("mirror-copy");
        studio.set_mirror(false);
        let from = camera.locate(Vec3::X * 0.1);
        assert!(studio.grab_flesh(&camera, camera.ray(from[0], from[1])));
        pull(&mut studio, &camera, from, [0.12, 0.05]);
        studio.plant();
        let elbow = camera.locate(at(&studio, "limb.1"));
        pull(&mut studio, &camera, elbow, [0.14, -0.06]);
        studio.drop_joint();
        // Something on the arm that has to come along.
        let [a, b] = ["limb.1", "limb.2"].map(|joint| at(&studio, joint));
        scar(&mut studio, &camera, a.lerp(b, 0.3), a.lerp(b, 0.7));
        let elbow = studio.handle_named("limb.1").unwrap();
        assert!(studio.set_tone(elbow, 0.8));
        studio.drop_joint();
        haul(&mut studio, &camera, "limb.2", [0.05, 0.1], Tool::Pose);
        let single = look(&studio);
        assert!(!studio.can_copy_across("body.0"));
        assert!(studio.can_copy_across("limb.2"));

        assert_eq!(studio.copy_across("limb.2").as_deref(), Some("limb_left.2"));
        assert_eq!(studio.handles().len(), 7);
        assert!(!studio.can_copy_across("limb_left.2"));
        assert_even(&studio);
        assert_scars_even(&studio);
        let elbow = studio.handle_named("limb_right.1").unwrap();
        assert_eq!(studio.tone(elbow), 0.8);
        let paired = look(&studio);
        assert_eq!(paired.1, 2 * single.1);
        studio.save().unwrap();
        let again = look(&reopened(&path));
        assert_eq!((again.1, &again.2), (paired.1, &paired.2));
        let gaps = again.0.iter().zip(&paired.0).map(|(a, b)| a.distance(*b));
        assert!(gaps.fold(0.0, f32::max) < 1e-3);

        studio.undo();
        assert!(look(&studio) == single);
        studio.redo();
        assert!(look(&studio) == paired);
        // From now on they go together.
        studio.set_mirror(true);
        haul(&mut studio, &camera, "limb_right.2", [0.0, 0.1], Tool::Pose);
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn a_rib_from_before_the_mirror_gets_a_twin() {
        let (mut studio, camera, path) = ball("mirror-copy-rib");
        studio.set_mirror(false);
        rib(&mut studio, &camera, 0.0);
        assert_eq!(studio.armature.plates().len(), 1);
        let name = studio.armature.plates()[0].name.clone();
        assert!(studio.can_copy_across(&name));
        assert!(studio.copy_across(&name).is_some());
        assert!(Side::of(studio.picked().unwrap()).is_some());
        assert_eq!(studio.armature.plates().len(), 2);
        assert_plates_even(&studio);
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn a_strung_muscle_gets_a_twin() {
        let (mut studio, _, path) = ball("mirror-copy-muscle");
        let flesh = studio.flesh();
        let on = |x: f32, y: f32| flesh.raycast(Vec3::new(x, y, 1.0), Vec3::NEG_Z).unwrap();
        let ends = [on(0.06, -0.09), on(0.06, 0.09)];
        let strap = flesh_kernel::Strap::between("new", flesh, ends).unwrap();
        let document = studio.document.as_mut().unwrap();
        let name = document.add_strap(&strap, Called::Alone).unwrap();
        document.release();
        studio.armature = document.build().armature.unwrap();
        studio.repose();
        assert!(studio.can_copy_across(&name));
        let new = studio.copy_across(&name).unwrap();
        assert_eq!(Side::of(&new), Some(Side::Left));
        assert_eq!(studio.armature.straps().len(), 2);
        assert!(!studio.can_copy_across(&new));
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn a_moved_plate_takes_its_twin_along() {
        let (mut studio, camera, path) = ball("moved");
        rib(&mut studio, &camera, 0.0);
        let old = studio.armature.plates()[0].clone();
        let twin = studio.other(&old.name).unwrap();
        let twin = studio.plate_named(&twin).unwrap().clone();

        // Only its looks changed, so the twin stays where it is.
        let mut changed = old.clone();
        changed.depth = -1.0;
        let after = studio.twin_of_changed(&changed).unwrap();
        assert_eq!(
            after,
            Plate {
                depth: -1.0,
                ..twin.clone()
            }
        );

        for corner in &mut changed.outline {
            *corner += Vec3::new(0.01, 0.02, 0.0);
        }
        changed.outline.pop();
        let after = studio.twin_of_changed(&changed).unwrap();
        let flipped: Vec<_> = changed.outline.iter().map(|p| mirrored(*p)).collect();
        assert_eq!(after.name, twin.name);
        assert_eq!((after.outline, after.depth), (flipped, -1.0));
        studio.set_mirror(false);
        assert_eq!(studio.twin_of_changed(&changed), None);
        clean_up(path);
    }

    #[test]
    fn strings_from_arms_come_in_pairs() {
        let (mut studio, camera, path) = ball("mirror-strings");
        grow_arm(&mut studio, &camera);
        let place = |i: usize| {
            let (sin, cos) = (i as f32 * 0.063).sin_cos();
            camera.locate(Vec3::new(0.05 + 0.02 * cos, 0.03 * sin - 0.07, 0.11))
        };
        assert!(studio.plate_draw(&camera, place(0)));
        (1..100).for_each(|i| studio.plate_drag(&camera, place(i)));
        studio.plate_release();
        assert_plates_even(&studio);
        // Dragged over the body, reshaped and sharpened, they are still a pair.
        let old = studio.armature.plates()[0].outline.clone();
        let from = studio.gizmo(&camera).unwrap().middle;
        assert!(studio.select_press(&camera, from, 0.01));
        for i in 1..=10 {
            studio.select_drag(&camera, [from[0], from[1] + 0.01 * i as f32]);
        }
        studio.select_release();
        assert_ne!(studio.armature.plates()[0].outline, old);
        assert_plates_even(&studio);
        assert!(studio.remove_corner(1) && studio.sharpen_corner(2));
        assert_plates_even(&studio);
        assert!(studio.armature.plates().iter().all(|p| p.sharp == [2]));
        studio.stretch_skin(true);
        studio.finish_dial();
        studio.save().unwrap();
        assert!(
            reopened(&path)
                .armature
                .plates()
                .iter()
                .all(|plate| plate.stretches)
        );
        let loose = studio
            .dials()
            .iter()
            .position(|dial| dial.label == crate::settings::FLOPPY);
        for value in [0.2, 0.5] {
            studio.set_dial(loose.unwrap(), value);
        }
        studio.finish_dial();
        studio.save().unwrap();
        for studio in [&studio, &reopened(&path)] {
            assert!(
                studio
                    .armature
                    .plates()
                    .iter()
                    .all(|plate| plate.loose == 0.5)
            );
        }

        let blade =
            |studio: &Studio| camera.locate(studio.flesh().plate("plate1_left").unwrap().origin);
        let elbow = camera.locate(at(&studio, "limb_left.1"));
        assert!(studio.string_pull(&camera, elbow, REACH));
        studio.string_drag(&camera, blade(&studio));
        let end = blade(&studio);
        studio.string_release(&camera, end, REACH);
        let ends = |studio: &Studio| -> Vec<(String, String)> {
            let ties = studio.armature.ties().iter();
            ties.map(|tie| (tie.from.to_string(), tie.to.join(" ")))
                .collect()
        };
        let pairs = [
            ("limb_left.1", "plate1_left"),
            ("limb_right.1", "plate1_right"),
        ];
        assert_eq!(
            ends(&studio),
            pairs.map(|(from, to)| (from.to_owned(), to.to_owned()))
        );

        haul(
            &mut studio,
            &camera,
            "limb_left.2",
            [-0.04, 0.16],
            Tool::Pose,
        );
        assert_plates_even(&studio);
        // Show one where it belongs, and the other learns it too.
        let from = blade(&studio);
        assert!(studio.can_teach("plate1_left"));
        assert!(studio.string_press(&camera, from, REACH));
        let to = [from[0] + 0.01, from[1] + 0.02];
        studio.string_drag(&camera, to);
        studio.string_release(&camera, to, REACH);
        assert!(
            studio
                .armature
                .ties()
                .iter()
                .all(|tie| tie.lesson.is_some())
        );
        assert_plates_even(&studio);
        studio.save().unwrap();
        assert_plates_even(&reopened(&path));
        assert!(studio.string_delete("string1_right"));
        assert!(studio.armature.ties().is_empty());
        clean_up(path);
    }

    pub(in crate::studio) fn pull_fan(
        studio: &mut Studio,
        camera: &OrbitCamera,
        from: [f32; 2],
        by: [f32; 2],
    ) {
        assert!(
            studio.fan_press(camera, from) || studio.fan_pull(camera, from),
            "nothing at {from:?}"
        );
        for i in 1..=5 {
            let t = i as f32 / 5.0;
            studio.fan_drag(camera, [from[0] + by[0] * t, from[1] + by[1] * t]);
        }
        assert!(studio.fan_release());
    }

    fn turn_dial(studio: &mut Studio, index: usize, value: f32) {
        studio.set_fan_dial(index, value);
        assert!(studio.fan_release());
    }

    #[test]
    fn fins_come_in_pairs_from_the_side_and_alone_on_the_back() {
        for is_pair in [true, false] {
            let (mut studio, mut camera, path) = ball("side-fins");
            camera.yaw = std::f32::consts::FRAC_PI_2;
            let mut from = camera.locate(Vec3::ZERO);
            from[1] += 0.02;
            if !is_pair {
                // Just inside the top edge.
                let is_hit = |at: [f32; 2]| {
                    let ray = camera.ray(at[0], at[1]);
                    studio.flesh().raycast(camera.eye(), ray).is_some()
                };
                while is_hit([from[0], from[1] - 0.006]) {
                    from[1] -= 0.002;
                }
            }
            let by = if is_pair { [0.0, 0.3] } else { [0.0, -0.2] };
            pull_fan(&mut studio, &camera, from, by);
            assert_even(&studio);
            let is_off = studio.handles().iter().any(|h| h.position.x.abs() > 0.03);
            assert_eq!(is_off, is_pair);
            clean_up(path);
        }
    }

    #[test]
    fn hands_come_in_pairs_and_can_be_tuned() {
        let (mut studio, camera, path) = ball("hands");
        grow_arm(&mut studio, &camera);
        let bare = studio.document.as_ref().unwrap().text();
        let wrist = camera.locate(at(&studio, "limb_left.2"));
        pull_fan(&mut studio, &camera, wrist, [0.1, -0.03]);
        assert_even(&studio);
        assert_eq!(studio.fans.last().unwrap().names.rays.len(), 5);
        let hand = studio.document.as_ref().unwrap().text();

        // None of them is a thumb by itself. One more finger, on both sides.
        assert!(studio.fans.last().unwrap().plan.nudges.is_empty());
        turn_dial(&mut studio, 0, 6.0);
        assert_even(&studio);
        assert_eq!(studio.armature.webs().len(), 10);
        turn_dial(&mut studio, 2, 0.0);
        assert!(studio.armature.webs().is_empty());
        assert_even(&studio);
        studio.undo();
        assert_eq!(studio.armature.webs().len(), 10);
        studio.undo();
        assert_eq!(studio.document.as_ref().unwrap().text(), hand);
        assert_eq!(studio.fan_dials()[0].value, 5.0);

        // Picking a fin leaves the hand alone.
        assert!(studio.set_piece("fin"));
        assert_eq!(studio.document.as_ref().unwrap().text(), hand);
        assert_eq!(studio.fan_dials()[0].value, 9.0);
        studio.undo();
        assert_eq!(studio.document.as_ref().unwrap().text(), bare);
        studio.redo();
        assert_even(&studio);

        // A finger of its own swings, and so does its twin.
        let names = studio.fans.last().unwrap().names.rays.clone();
        let count = studio.handles().len();
        let tip = at(&studio, &format!("{}.2", studio.fans[0].names.rays[2]));
        pull_fan(&mut studio, &camera, camera.locate(tip), [0.02, 0.06]);
        assert!(!names.is_empty());
        assert_eq!(studio.handles().len(), count);
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn fingers_keep_their_names_when_an_older_one_is_cut_off() {
        let (mut studio, camera, path) = ball("names");
        grow_arm(&mut studio, &camera);
        let wrist = camera.locate(at(&studio, "limb_left.2"));
        pull_fan(&mut studio, &camera, wrist, [0.1, -0.03]);
        let hand = studio.fans.last().unwrap().names.clone();
        let elbow = camera.locate(at(&studio, "limb_left.1"));
        pull_fan(&mut studio, &camera, elbow, [0.02, 0.2]);
        let fin = studio.fans.last().unwrap().names.clone();
        assert!(fin.rays.iter().all(|name| !hand.rays.contains(name)));

        let cut = studio.handle_named(&format!("{}.1", hand.rays[1])).unwrap();
        assert!(studio.delete(cut));
        assert!(
            studio
                .handle_named(&format!("{}.1", hand.rays[1]))
                .is_none()
        );
        let tips = |studio: &Studio| -> Vec<Vec3> {
            let tip = |name: &String| at(studio, &format!("{name}.1"));
            fin.rays.iter().map(tip).collect()
        };
        let before = tips(&studio);
        let last = at(&studio, &format!("{}.2", fin.rays[2]));
        pull_fan(&mut studio, &camera, camera.locate(last), [0.0, 0.02]);
        let made = &studio.fans.last().unwrap().names;
        assert_eq!((&made.rays, &made.webs), (&fin.rays, &fin.webs));
        for (i, (a, b)) in before.iter().zip(tips(&studio)).enumerate() {
            assert!(a.distance(b) < 0.05, "finger {i} went from {a} to {b}");
        }
        // The ones that stay keep theirs when there is one more.
        let count = fin.rays.len();
        turn_dial(&mut studio, 0, count as f32 + 1.0);
        let more = &studio.fans.last().unwrap().names.rays;
        assert_eq!(more[..count], fin.rays[..]);
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn a_piece_is_pulled_out_on_both_sides_and_kept_as_another() {
        let (mut studio, camera, path) = ball("claws");
        grow_arm(&mut studio, &camera);
        let bare = studio.document.as_ref().unwrap().text();
        assert!(studio.set_piece("claw"));
        assert!(studio.fan_dials().is_empty());
        let wrist = camera.locate(at(&studio, "limb_left.2"));
        pull_fan(&mut studio, &camera, wrist, [0.1, -0.03]);
        assert_even(&studio);
        let claw = studio.handle_named("claw1_left.1").unwrap();
        let (solid, form) = studio.solid(claw).unwrap();
        assert!(solid == 1.0 && form.sharp > 0.8);
        // It ends where the pointer is.
        let tip = camera.locate(at(&studio, "claw1_left.1"));
        assert!((tip[0] - wrist[0] - 0.1).abs() < 0.01, "{tip:?} {wrist:?}");

        // The arm with its claw is a piece too, but the body is none.
        assert!(!studio.can_keep(studio.handle_named("body.0").unwrap_or(0)));
        let arm = studio.handle_named("limb_left.1").unwrap();
        assert!(studio.can_keep(arm));
        let text = studio.as_piece(arm, "arm").unwrap();
        assert!(text.contains("claw1_left"), "{text}");
        assert!(flesh_creature::pieces::read("arm", &text).is_ok());

        studio.undo();
        assert_eq!(studio.document.as_ref().unwrap().text(), bare);
        assert_even(&studio);
        studio.redo();
        assert!(studio.handle_named("claw1_right.1").is_some());

        // One that never gets out of the body is not there.
        let before = studio.document.as_ref().unwrap().text();
        let ray = camera.ray(wrist[0] - 0.05, wrist[1]);
        if studio.flesh().raycast(camera.eye(), ray).is_some() {
            assert!(studio.fan_pull(&camera, [wrist[0] - 0.05, wrist[1]]));
            assert!(!studio.fan_release());
            assert_eq!(studio.document.as_ref().unwrap().text(), before);
        }
        clean_up(path);
    }

    #[test]
    fn a_piece_in_the_middle_is_its_own_mirror_image() {
        let (mut studio, mut camera, path) = ball("deer");
        assert!(studio.set_piece("deer"));
        camera.yaw = std::f32::consts::FRAC_PI_2;
        let edge = 0.9 * studio.flesh().bounding_sphere().1;
        let front = camera.locate(Vec3::Z * edge);
        let nose = camera.locate(Vec3::Z * 0.4);
        pull_fan(
            &mut studio,
            &camera,
            front,
            [nose[0] - front[0], nose[1] - front[1]],
        );
        assert_eq!(studio.armature.heads().len(), 1);
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn a_head_is_pulled_out_and_aimed() {
        let (mut studio, mut camera, path) = ball("heads");
        let bare = studio.document.as_ref().unwrap().text();
        assert!(studio.set_piece("head"));
        // From the side, out of the front.
        camera.yaw = std::f32::consts::FRAC_PI_2;
        let front = camera.locate(Vec3::Z * 0.09);
        let nose = camera.locate(Vec3::Z * 0.4);
        let by = [nose[0] - front[0], nose[1] - front[1]];
        pull_fan(&mut studio, &camera, front, by);
        assert_eq!(studio.armature.heads().len(), 1);
        assert_eq!(studio.flesh.heads().len(), 1);
        assert_even(&studio);
        let nose = |studio: &Studio| {
            let head = studio.flesh.heads()[0].posed;
            head.origin + head.turn * Vec3::Z * head.length
        };
        let there = nose(&studio);
        assert!(there.distance(Vec3::Z * 0.4) < 0.03, "{there}");
        assert!((studio.flesh.heads()[0].posed.turn * Vec3::Y).y > 0.9);

        // A pull on the snout aims it, and it stays the same head.
        let name = studio.armature.heads()[0].name.clone();
        pull_fan(&mut studio, &camera, camera.locate(there), [0.0, 0.1]);
        assert!(nose(&studio).y > there.y + 0.02);
        assert_eq!(studio.armature.heads().len(), 1);
        assert_eq!(studio.armature.heads()[0].name, name);
        studio.undo();

        // It keeps the shape that it was pulled into.
        let brow = camera.locate(Vec3::new(0.0, 0.07, 0.25));
        assert!(studio.press_shape(&camera, camera.ray(brow[0], brow[1]), None));
        let ray = camera.ray(brow[0], brow[1] + 0.1);
        assert!(studio.pull_shape(camera.eye(), ray));
        studio.release_shape();
        let shape = studio.armature.heads()[0].map.clone();
        assert_ne!(shape, HeadMap::plain());
        // And its mouth.
        let lip = camera.locate(Vec3::new(0.0, -0.02, 0.33));
        assert!(studio.jaw_press(&camera, camera.ray(lip[0], lip[1])));
        studio.jaw_release();
        let mouth = studio.armature.heads()[0].mouth;
        assert!(mouth.is_some());
        let bone = |studio: &Studio| {
            let end = studio.armature.find(&studio.armature.heads()[0].home);
            studio.armature.joint_at_rest(end.unwrap()).radius
        };
        let thin = bone(&studio);
        pull_fan(&mut studio, &camera, camera.locate(there), [0.0, 0.1]);
        assert_eq!(studio.armature.heads().len(), 1);
        assert_eq!(studio.armature.heads()[0].map, shape);
        assert_eq!(studio.armature.heads()[0].mouth, mouth);
        // The bone inside stays as thin as the pushed in skin made it.
        assert!((bone(&studio) - thin).abs() < 1e-5, "{}", bone(&studio));
        studio.undo();
        studio.undo();
        studio.undo();

        // With an eye on it, a pull still aims it and does not grow another.
        let eye_and_ray = |at: Vec3| {
            let at = camera.locate(at);
            (camera.eye(), camera.ray(at[0], at[1]))
        };
        let (eye, cheek) = eye_and_ray(Vec3::new(0.0, 0.03, 0.22));
        assert!(studio.nose_under(eye, cheek).is_none());
        assert!(studio.eye_press(&camera, cheek));
        studio.eye_release();
        let (_, snout) = eye_and_ray(there - Vec3::Z * 0.02);
        let handle = studio.nose_under(eye, snout).unwrap();
        studio.grab(handle, &camera, snout, crate::Tool::Stretch);
        let (_, higher) = eye_and_ray(there + Vec3::new(0.0, 0.08, -0.02));
        studio.pull(eye, higher, flesh_kernel::Follow::Limb);
        studio.drop_joint();
        assert!((nose(&studio).y - there.y - 0.08).abs() < 0.01);
        assert_eq!(studio.armature.heads().len(), 1);
        assert_eq!(studio.armature.eyes().len(), 2);
        // A fin on the head is something new.
        assert!(studio.set_piece("fin"));
        assert!(studio.nose_under(eye, snout).is_none());
        assert!(studio.set_piece("head"));
        studio.undo();
        studio.undo();

        // Two of them, and back.
        studio.fan_is_next = false;
        assert_eq!(studio.fan_dials().len(), 2);
        turn_dial(&mut studio, 0, 2.0);
        assert_eq!(studio.armature.heads().len(), 2);
        assert_even(&studio);
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.heads(), studio.armature.heads());
        studio.undo();
        studio.undo();
        assert_eq!(studio.document.as_ref().unwrap().text(), bare);
        assert!(studio.armature.heads().is_empty());
        clean_up(path);
    }

    #[test]
    fn fins_on_the_middle_stay_there_and_skin_can_go() {
        let (mut studio, mut camera, path) = ball("fins");
        assert!(studio.set_piece("fin"));
        // From the side, on top.
        camera.yaw = std::f32::consts::FRAC_PI_2;
        let top = camera.locate(Vec3::Y * 0.09);
        pull_fan(&mut studio, &camera, top, [0.02, 0.2]);
        let made = studio.fans.last().unwrap().clone();
        assert_eq!(made.halves, Halves::Alone);
        assert_eq!(studio.armature.webs().len(), 8);
        for ray in &made.names.rays {
            assert!(at(&studio, &format!("{ray}.2")).x.abs() < 1e-3);
        }
        assert_even(&studio);

        // From the front it goes across, like a tail or a crest.
        studio.undo();
        camera.yaw = 0.0;
        let top = camera.locate(Vec3::Y * 0.09);
        pull_fan(&mut studio, &camera, top, [0.0, 0.2]);
        let made = studio.fans.last().unwrap().clone();
        assert!(
            matches!(made.halves, Halves::Across(_)),
            "{:?}",
            made.halves
        );
        assert_even(&studio);
        assert_eq!(studio.armature.webs().len(), 8);

        // Skin is pulled in by hand, on both sides.
        let on_skin = |studio: &Studio, web: usize| {
            let name = &studio.fans.last().unwrap().names.webs[web];
            let mut webs = studio.flesh.webs().iter().rev();
            let web = webs.find(|web| *web.web == **name).unwrap();
            camera.locate(web.panel.point(0.5, 0.9))
        };
        let from = on_skin(&studio, 3);
        pull_fan(&mut studio, &camera, from, [0.0, -0.06]);
        let plan = &studio.fans.last().unwrap().plan;
        assert!(plan.shape.skin < 0.9, "{plan:?}");
        assert_even(&studio);
        let from = on_skin(&studio, 3);
        let name = studio.web_under(camera.eye(), camera.ray(from[0], from[1]));
        assert!(studio.web_delete(&name.unwrap()));
        assert_eq!(studio.armature.webs().len(), 6);
        assert_even(&studio);
        studio.undo();
        assert_eq!(studio.armature.webs().len(), 8);

        // What was saved is what comes back.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.webs(), studio.armature.webs());
        clean_up(path);
    }

    #[test]
    fn wings_lie_on_the_back_where_they_are_pulled() {
        let folder = std::env::temp_dir().join(format!("flesh-wings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let document = Document::create_from(&path, flesh_creature::Clay::Torso).unwrap();
        let mut studio = Studio::open(document).unwrap();
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (std::f32::consts::PI, 0.0);
        let (middle, radius) = studio.flesh().bounding_sphere();
        let place = middle + Vec3::new(0.12 * radius, 0.2 * radius, 0.0);
        let from = camera.locate(place - Vec3::Z * radius);
        let ray = camera.ray(from[0], from[1]);
        let skin = studio.flesh().raycast(camera.eye(), ray).unwrap();
        studio.find_pieces();
        assert!(studio.set_piece("wing"));
        let side = (camera.locate(Vec3::X)[0] - camera.locate(Vec3::ZERO)[0]).signum();
        pull_fan(&mut studio, &camera, from, [0.25 * side, 0.1]);
        let made = studio.fans.last().unwrap().clone();
        assert!(matches!(made.halves, Halves::Twins(_)), "{:?}", made.halves);
        for ray in &made.names.rays {
            // Not through the body, and not off it either.
            let tip = at(&studio, &format!("{ray}.2"));
            assert!((tip.z - skin.z).abs() < 0.1 * radius, "{tip} and {skin}");
        }
        assert_even(&studio);

        // The outer bones get shorter, and the middle ones stay.
        let length = |studio: &Studio, ray: usize| {
            let ray = &studio.fans.last().unwrap().names.rays[ray];
            at(studio, &format!("{ray}.0")).distance(at(studio, &format!("{ray}.2")))
        };
        let before = [0, 1].map(|ray| length(&studio, ray));
        turn_dial(&mut studio, 7, 0.6);
        let after = [0, 1].map(|ray| length(&studio, ray));
        assert!(after[0] < 0.6 * before[0] && after[1] > 0.9 * before[1]);
        assert_even(&studio);
        clean_up(path);
    }

    #[test]
    fn a_click_on_a_fan_changes_nothing() {
        let (mut studio, camera, path) = ball("fan-click");
        let side = camera.locate(Vec3::X * 0.09);
        assert!(studio.fan_pull(&camera, side));
        assert!(!studio.fan_release());
        assert!(!studio.can_undo());
        pull_fan(&mut studio, &camera, side, [0.15, 0.02]);
        let text = studio.document.as_ref().unwrap().text();
        let tip = at(&studio, &format!("{}.2", studio.fans[0].names.rays[2]));
        assert!(studio.fan_press(&camera, camera.locate(tip)));
        assert!(studio.fan_release());
        assert_eq!(studio.document.as_ref().unwrap().text(), text);
        studio.undo();
        assert!(!studio.can_undo());
        clean_up(path);
    }

    #[test]
    fn turning_the_mirror_is_one_step_to_undo() {
        let (mut studio, _, path) = ball("mirror-undo");
        studio.turn_mirror(true);
        studio.turn_mirror(false);
        // Turning on what is on already was no step.
        studio.undo();
        assert!(studio.is_mirrored());
        studio.redo();
        assert!(!studio.is_mirrored());
        clean_up(path);
    }
}
