//! Pulling the flesh of a limb out or in on one side of it.

use std::{f32::consts::TAU, sync::Arc};

use flesh_kernel::{Contour, Part, Shaped, TaperedCapsule, Vec3, mirrored};

use crate::{
    OrbitCamera, Studio,
    shape::{LEAST_SEEN, pulled},
};

/// How many numbers go around a limb that never was pulled before.
const SPOKES: usize = 16;
/// How far apart the rows of one are, relative to how thick it is.
const STEP: f32 = 0.6;
/// A pull reaches at least this far around, relative to how thick the limb is there.
const LEAST_REACH: f32 = 0.35;
/// How far off the skin of the chosen limb can be, relative to how thick that is there.
const NEAR: f32 = 1.0;
/// A pull goes no further than this in either direction, relative to how far around it
/// reaches out, and to how thick the limb is there going in.
const FURTHEST: [f32; 2] = [0.7, 2.5];

/// The side of a limb in the hand.
pub(crate) struct SidePull {
    limb: Arc<str>,
    hit: Vec3,
    facing: Vec3,
    /// Which way a pull makes the limb bigger there, as seen from the camera.
    seen: Vec3,
    contour: Arc<Contour>,
    /// How much each number of that goes along, so that the place in hand goes one meter.
    shares: Vec<f32>,
    /// How far the skin of the limb is below the place that was taken hold of.
    gap: f32,
    limits: [f32; 2],
}

/// The bones of a limb from its first point to its last.
struct Limb<'a> {
    name: Arc<str>,
    bones: Vec<&'a Part>,
    contour: Option<Arc<Contour>>,
}

impl Limb<'_> {
    /// The bone that has a row, and where on it.
    fn row(&self, row: usize, rows: usize) -> (usize, f32) {
        let at = row as f32 / (rows - 1) as f32 * self.bones.len() as f32;
        let bone = (at as usize).min(self.bones.len() - 1);
        (bone, at - bone as f32)
    }

    /// The skin of a limb that has none of its own, in the shape that it has. `level` is
    /// how thick its bones would be with one that is the same all over.
    fn level(&self, level: &[TaperedCapsule]) -> Option<Arc<Contour>> {
        let steps = self.bones.iter().map(|part| {
            let [a, b] = part.rest.radii();
            part.rest.length() / (STEP * a.min(b)).max(1e-4)
        });
        let steps = steps.fold(2.0, f32::max).ceil() as usize;
        let steps = steps.min((Contour::ROWS[1] - 1) / self.bones.len()).max(1);
        let rows = steps * self.bones.len() + 1;
        let numbers = (0..rows).flat_map(|row| {
            let (bone, t) = self.row(row, rows);
            let is = self.bones[bone].rest.radius(t);
            [is / level[bone].radius(t).max(1e-6); SPOKES]
        });
        Contour::new(numbers.collect(), SPOKES)
    }
}

impl Studio {
    /// The limb that a part of the flesh belongs to, if it is one that can have a skin.
    fn limb_of(&self, part: &str) -> Option<Limb<'_>> {
        let (name, _) = part.rsplit_once('.')?;
        let bones: Vec<_> = (1..)
            .map_while(|i| self.flesh().part(&format!("{name}.{i}")))
            .collect();
        let is_soft = |part: &&Part| part.rest.length() > 0.0;
        if bones.is_empty() || !bones.iter().all(is_soft) {
            return None;
        }
        let contour = bones[0].rest.shape().map(|shaped| shaped.contour.clone());
        Some(Limb {
            name: name.into(),
            bones,
            contour,
        })
    }

    /// The skin of a limb, and for each of its numbers the place on the bone and the one on
    /// the skin.
    #[expect(clippy::type_complexity)]
    pub(crate) fn skin_places(&self, name: &str) -> Option<(String, Arc<Contour>, Vec<[Vec3; 2]>)> {
        let limb = self.limb_of(&format!("{name}.1"))?;
        let contour = limb.contour.clone()?;
        if !self.can_have_skin(&limb.name) {
            return None;
        }
        let [rows, spokes] = [contour.means().len(), contour.spokes()];
        let places = (0..rows * spokes).map(|i| {
            let (bone, t) = limb.row(i / spokes, rows);
            let around = (i % spokes) as f32 / spokes as f32 * TAU;
            let bone = &limb.bones[bone].posed;
            let on = bone.start().lerp(bone.end(), t);
            [on, bone.skin_at(t, around).0]
        });
        Some((limb.name.to_string(), contour, places.collect()))
    }

    /// Takes hold of the side of the limb under a ray. `None` if it cannot have a skin of
    /// its own.
    pub(crate) fn take_side(
        &self,
        camera: &OrbitCamera,
        ray: Vec3,
        chosen: Option<usize>,
    ) -> Option<SidePull> {
        self.document.as_ref()?;
        let hit = self.seen().raycast(camera.eye(), ray)?;
        let closest = |limb: &Limb<'_>| {
            let bones = limb.bones.iter().enumerate();
            let heights = bones.map(|(i, part)| (i, part.posed.coords(hit)));
            heights.min_by(|a, b| a.1.height.total_cmp(&b.1.height))
        };
        let chosen = chosen.and_then(|joint| self.limb_of(self.handle_name(joint)));
        let chosen = chosen.filter(|limb| {
            closest(limb).is_some_and(|(bone, at)| {
                let [a, b] = limb.bones[bone].posed.radii();
                at.height < NEAR * a.max(b)
            })
        });
        let limb = chosen.or_else(|| {
            let weights = self.flesh().weights(hit, 0.0);
            let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
            // The end of a limb without a skin gets that of a head, which can have a mouth.
            let limb = self.limb_of(&part.name)?;
            let is_end = limb.bones.last().is_some_and(|last| last.name == part.name);
            (limb.contour.is_some() || !is_end).then_some(limb)
        })?;
        if !self.can_have_skin(&limb.name) {
            return None;
        }
        let contour = limb
            .contour
            .clone()
            .or_else(|| limb.level(&self.leveled(&limb)?))?;
        let (bone, at) = closest(&limb)?;
        let around = at.direction.x.atan2(at.direction.z);
        let rest = &limb.bones[bone].rest;
        let (middle, away) = rest.skin_at(at.t, around);
        let long: f32 = limb.bones.iter().map(|part| part.rest.length()).sum();
        let reach = (self.pinch_size * long).max(LEAST_REACH * away);
        // A limb in the middle stays the same on both sides.
        let has_twin = self.other(&limb.bones[0].name).is_some();
        let twin = (self.is_mirrored() && !has_twin).then(|| mirrored(middle));
        let out = |bone: &TaperedCapsule, t: f32, p: Vec3| {
            let on = bone.start().lerp(bone.end(), t);
            (p - on).normalize_or_zero()
        };
        let faces = out(rest, at.t, middle);
        let [rows, spokes] = [contour.means().len(), contour.spokes()];
        let shares = (0..rows * spokes).map(|i| {
            let (bone, t) = limb.row(i / spokes, rows);
            let around = (i % spokes) as f32 / spokes as f32 * TAU;
            let bone = &limb.bones[bone].rest;
            let (p, away) = bone.skin_at(t, around);
            let share = |middle: Vec3, faces: Vec3| {
                let far = p.distance(middle) / reach;
                // The other side of a thin limb is close too, but it stays.
                let same_side = (0.2 + out(bone, t, p).dot(faces)).clamp(0.0, 1.0);
                (-0.5 * far * far).exp() * same_side
            };
            let own = share(middle, faces);
            let share = twin.map_or(own, |twin| own.max(share(twin, mirrored(faces))));
            let number = contour.numbers()[i];
            share * number / away.max(1e-5)
        });
        let mut shares: Vec<f32> = shares.collect();
        // So that the skin at the place itself goes all the way.
        let span = [bone as f32, bone as f32 + 1.0].map(|at| at / limb.bones.len() as f32);
        let went = {
            let by = 0.1 * away;
            let to = contour.with(|i| by * shares[i])?;
            let bone = rest.clone().shaped(Some(Shaped { contour: to, span }));
            let from = rest.clone().shaped(Some(Shaped {
                contour: contour.clone(),
                span,
            }));
            (bone.skin_at(at.t, around).1 - from.skin_at(at.t, around).1) / by
        };
        if went < 1e-3 {
            return None;
        }
        shares.iter_mut().for_each(|share| *share /= went);
        let [_, up, facing] = camera.axes();
        let posed = &limb.bones[bone].posed;
        let seen = out(posed, at.t, hit).reject_from_normalized(facing);
        Some(SidePull {
            limb: limb.name.clone(),
            hit,
            facing,
            // Skin that faces the camera comes closer with a pull up.
            seen: if seen.length() < LEAST_SEEN { up } else { seen },
            contour,
            shares,
            gap: at.height.max(0.0),
            limits: [-FURTHEST[0] * away, FURTHEST[1] * reach],
        })
    }

    /// The bones of a limb at rest as they are once it has a skin. That is when their
    /// thickness goes on smoothly from one to the next.
    fn leveled(&self, limb: &Limb<'_>) -> Option<Vec<TaperedCapsule>> {
        let mut armature = self.armature.clone();
        for bone in &limb.bones {
            let joint = armature.find(&bone.name)?;
            armature.set_aspect(joint, armature.aspect(joint));
        }
        let field = armature.compile().ok()?;
        let bones = limb.bones.iter();
        bones
            .map(|bone| Some(field.part(&bone.name)?.rest.clone()))
            .collect()
    }

    fn can_have_skin(&self, limb: &str) -> bool {
        let document = self.document.as_ref();
        document.is_some_and(|document| document.is_bone(limb))
    }

    /// Pulls the side of a limb in hand, and its twin if the mirror is on.
    pub(crate) fn pull_side(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some(side_pull) = &self.side_pull else {
            return true;
        };
        let Some(pull) = pulled([side_pull.hit, side_pull.facing], origin, ray) else {
            return true;
        };
        let mut by = pull.dot(side_pull.seen) / side_pull.seen.length_squared();
        if by > 0.0 {
            // What is under other flesh has to come out of that first.
            by += by.min(side_pull.gap);
        }
        let [least, most] = side_pull.limits;
        let by = by.clamp(least, most + side_pull.gap);
        let Some(skin) = side_pull.contour.with(|i| by * side_pull.shares[i]) else {
            return true;
        };
        let limb = side_pull.limb.clone();
        let twin = self.other(&format!("{limb}.0"));
        let twin = twin.and_then(|twin| twin.strip_suffix(".0").map(str::to_owned));
        self.hold_all();
        let Some(document) = &mut self.document else {
            return false;
        };
        if !document.set_limb_skin(&limb, &skin) {
            return false;
        }
        if let Some(twin) = twin
            && let Some(skin) = skin.mirrored()
        {
            document.also(|document| document.set_limb_skin(&twin, &skin));
        }
        let Some(armature) = document.build().armature else {
            return false;
        };
        self.armature = armature;
        self.reshaped();
        true
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    const HAND: &str = "creature hand {
        anatomy {
            bone palm {
                points = [(0, 0, 0), (0, 0.2, 0)]
                radius = 0.06
            }
            bone thumb_left {
                parent = palm.points[0.2]
                points = [(0.04, 0, 0), (0.12, 0.06, 0), (0.18, 0.12, 0)]
                radius = [0.03, 0.025, 0.02]
            }
            bone thumb_right {
                parent = palm.points[0.2]
                points = [(-0.04, 0, 0), (-0.12, 0.06, 0), (-0.18, 0.12, 0)]
                radius = [0.03, 0.025, 0.02]
            }
        }
    }";

    fn open(name: &str, source: &str) -> (Studio, OrbitCamera, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("hand.flesh");
        std::fs::write(&path, source).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.shape_spot(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        // Straight at the front, where the creature's left is on the right.
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera, path)
    }

    /// Pulls the skin at a place that far to the camera's right and up.
    fn pull(studio: &mut Studio, camera: &OrbitCamera, at: Vec3, by: [f32; 2], limb: Option<&str>) {
        let from = camera.locate(at);
        let ray = |t: f32| camera.ray(from[0] + by[0] * t, from[1] + by[1] * t);
        let chosen = limb.map(|limb| studio.handle_named(limb).unwrap());
        assert!(studio.press_shape(camera, ray(0.0), chosen));
        for t in [0.3, 0.7, 1.0] {
            assert!(studio.pull_shape(camera.eye(), ray(t)));
        }
        studio.release_shape();
    }

    /// How far out the skin of a bone is around its middle: front, left, back, right.
    fn around(studio: &Studio, bone: &str) -> [f32; 4] {
        let bone = &studio.flesh().part(bone).unwrap().rest;
        [0.0, 0.25, 0.5, 0.75].map(|turn| bone.skin_at(0.5, turn * TAU).1)
    }

    #[test]
    fn a_pull_swells_one_side_of_a_limb_and_its_twin() {
        let (mut studio, camera, path) = open("one-side", HAND);
        studio.set_mirror(true);
        let was = around(&studio, "thumb_left.1");
        let source = studio.contents().unwrap();
        let thumb = &studio.flesh().part("thumb_left.1").unwrap().posed;
        let middle = thumb.start().lerp(thumb.end(), 0.5);
        // It faces the camera, so up is out.
        pull(&mut studio, &camera, middle, [0.0, 0.04], None);
        let now = around(&studio, "thumb_left.1");
        assert!(now[0] > 1.3 * was[0], "{was:?} {now:?}");
        assert!((now[2] - was[2]).abs() < 0.02 * was[2], "{was:?} {now:?}");
        let twin = around(&studio, "thumb_right.1");
        for (i, j) in [(0, 0), (1, 3), (2, 2), (3, 1)] {
            assert!((now[i] - twin[j]).abs() < 2e-3 * was[0], "{now:?} {twin:?}");
        }
        // It is one step, and in the file.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!((around(&again, "thumb_left.1")[0] - now[0]).abs() < 1e-5);
        studio.undo();
        assert!(studio.contents().unwrap() == source && !studio.can_undo());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_first_pull_does_not_change_the_rest_of_the_limb() {
        let (mut studio, camera, path) = open("one-side-level", HAND);
        let bones = ["thumb_left.1", "thumb_left.2"];
        let looks = |studio: &Studio| {
            let parts = bones.map(|bone| studio.flesh().part(bone).unwrap().rest.clone());
            let out = |i: usize| parts[i / 20].skin_at((i % 20) as f32 / 19.0, 2.0).1;
            (0..40).map(out).collect::<Vec<_>>()
        };
        let was = looks(&studio);
        let thumb = &studio.flesh().part("thumb_left.1").unwrap().posed;
        let middle = thumb.start().lerp(thumb.end(), 0.5);
        pull(&mut studio, &camera, middle, [0.0, -1e-4], None);
        for (was, now) in was.iter().zip(looks(&studio)) {
            assert!((was - now).abs() < 0.02 * was, "{was} {now}");
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn where_limbs_meet_the_selected_one_swells() {
        let (mut studio, camera, path) = open("one-side-chosen", HAND);
        let at = studio.handles()[studio.handle_named("thumb_left.0").unwrap()].position;
        let palm = around(&studio, "palm.1");
        let thumb = &studio.flesh().part("thumb_left.1").unwrap().rest;
        let was = thumb.skin_at(0.1, 0.0).1;
        pull(&mut studio, &camera, at, [0.0, 0.08], Some("thumb_left.2"));
        assert_eq!(around(&studio, "palm.1"), palm);
        let thumb = &studio.flesh().part("thumb_left.1").unwrap().rest;
        assert!(thumb.skin_at(0.1, 0.0).1 > 1.5 * was);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_limb_can_be_thicker_where_it_starts_than_what_it_grows_from() {
        let (mut studio, camera, path) = open("one-side-start", HAND);
        let radius =
            |studio: &Studio, joint: &str| studio.thickness(studio.handle_named(joint).unwrap());
        let joints = ["palm.0", "palm.1", "thumb_right.0", "thumb_left.1"];
        let was = joints.map(|joint| radius(&studio, joint));
        let tip = studio.handle_named("thumb_left.2").unwrap();
        let first = studio.whole_limb(tip).unwrap();
        let start = studio.whole_limb_dials(first)[2].value;
        assert!(studio.set_whole_limb_dial(first, 2, 1.6 * start));
        studio.limb_release();
        studio.drop_joint();
        assert!((radius(&studio, "thumb_left.0") - 0.048).abs() < 1e-3);
        for (joint, was) in joints.iter().zip(was) {
            assert!((radius(&studio, joint) - was).abs() < 1e-6, "{joint}");
        }
        // Its own joints are the ones to click once it is selected.
        let palm = camera.locate(studio.handles()[0].position);
        assert_eq!(studio.handle_near(&camera, palm, 1.0), Some(0));
        let own = studio.handle_near_on(Some(tip), &camera, palm, 1.0);
        assert_eq!(own, studio.handle_named("thumb_left.0"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
