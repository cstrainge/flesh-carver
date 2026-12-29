//! Showing only some limbs, to work on those with nothing in the way.
//!
//! The rest of the creature is still there: poses, sculpting and files go by all of it. It is
//! only not drawn, and the pointer goes through it.

use std::{borrow::Cow, sync::Arc};

use flesh_kernel::{Field, JointId};

use super::{Part, Studio, locks::Which};
use crate::Lock;

/// The limbs that show while the rest is hidden.
#[derive(Clone, Default)]
pub(super) struct Isolated {
    /// Where each of them starts. Names outlive edits, and places do not.
    names: Vec<Arc<str>>,
    joints: Vec<JointId>,
}

/// The export groups that are out of sight, and the limbs and plates in them.
#[derive(Clone, Default)]
pub(super) struct HiddenGroups {
    groups: Vec<String>,
    parts: Vec<Arc<str>>,
}

/// The limb that a joint or a segment of a bone belongs to.
fn limb_of(part: &str) -> &str {
    part.split_once(['.', '/']).map_or(part, |(limb, _)| limb)
}

impl Studio {
    /// Whether all of the creature is in sight.
    fn shows_all(&self) -> bool {
        self.isolated.is_none() && self.hidden.parts.is_empty()
    }

    /// The export groups that are out of sight.
    pub fn hidden_groups(&self) -> &[String] {
        &self.hidden.groups
    }

    /// Hides everything in an export group, or shows it again. What grows from it stays, unless
    /// it is in there too. The export is the same either way. Returns false if there would be
    /// nothing left to see.
    pub fn hide_group(&mut self, group: &str, is_hidden: bool) -> bool {
        let before = self.hidden.clone();
        self.hidden.groups.retain(|own| own != group);
        if is_hidden {
            self.hidden.groups.push(group.to_owned());
        }
        self.find_hidden();
        self.seen();
        if !self.shows_all() && self.seen.get().is_none_or(Option::is_none) {
            self.hidden = before;
            self.seen.take();
            return false;
        }
        true
    }

    /// Finds what is in the hidden groups. Those that nothing is in anymore are forgotten.
    fn find_hidden(&mut self) {
        self.seen.take();
        let mut hidden = std::mem::take(&mut self.hidden);
        hidden.parts.clear();
        if !hidden.groups.is_empty() {
            let mut found = Vec::new();
            for part in self.parts_to_group() {
                let group = self.armature.export_layer(&part);
                if let Some(group) = group.filter(|group| hidden.groups.iter().any(|g| g == group))
                {
                    found.push(group.to_owned());
                    hidden.parts.push(limb_of(&part).into());
                }
            }
            hidden.groups.retain(|group| found.contains(group));
        }
        self.hidden = hidden;
    }

    fn is_in_hidden_group(&self, part: &str) -> bool {
        self.hidden.parts.iter().any(|own| **own == *limb_of(part))
    }

    /// What to draw, and what the pointer is on: all of the creature, or what is left of it
    /// when some is [`isolated`](Self::isolated) or [hidden](Self::hide_group).
    pub fn seen(&self) -> &Field {
        if self.shows_all() {
            return self.flesh();
        }
        let only = self.seen.get_or_init(|| {
            self.flesh().only(|name| {
                // A segment of a bone is no joint. It goes with its limb.
                if let Some((limb, _)) = name.split_once('/') {
                    let mut joints = self.points.iter();
                    return joints.any(|joint| {
                        limb_of(self.armature.name(*joint)) == limb && self.shows_bone(*joint)
                    });
                }
                // A plate goes with the bone that it lies on.
                let plate = self.plate_named(name);
                if plate.is_some() && self.is_in_hidden_group(name) {
                    return false;
                }
                if self.armature.heads().iter().any(|head| *head.name == *name) {
                    return !self.is_in_hidden_group(name);
                }
                let joint = self.armature.find(plate.map_or(name, |plate| &plate.home));
                joint.is_some_and(|joint| self.shows_bone(joint))
            })
        });
        only.as_ref().unwrap_or(self.flesh())
    }

    /// Where each limb starts that shows while the rest of the creature is hidden. `None` if
    /// all of it shows.
    pub fn isolated(&self) -> Option<&[JointId]> {
        self.isolated.as_ref().map(|only| &only.joints[..])
    }

    /// Hides everything except for some limbs and what grows from them. For a joint in the
    /// middle of a limb, the bone that leads there is the first that shows. Returns false if
    /// there would be nothing to see.
    pub fn isolate(&mut self, joints: &[JointId]) -> bool {
        let names = joints.iter().map(|joint| self.armature.name(*joint).into());
        let before = self.isolated.replace(Isolated {
            names: names.collect(),
            joints: joints.to_vec(),
        });
        self.seen.take();
        self.seen();
        let is_empty = self.seen.get().is_none_or(Option::is_none);
        if joints.is_empty() || is_empty {
            self.isolated = before;
            self.seen.take();
            return false;
        }
        true
    }

    /// Shows all of the creature again.
    pub fn show_all(&mut self) {
        self.isolated = None;
        self.hidden = HiddenGroups::default();
        self.seen.take();
    }

    /// What is selected and can be [isolated](Self::isolate): limbs, and joints.
    pub fn group_starts(&self) -> Vec<JointId> {
        let starts = self.group.iter().filter_map(|part| match part {
            Part::Limb(name) | Part::Joint(name) => self.armature.find(name),
            Part::Plate(_) | Part::Strap(_) => None,
        });
        starts.collect()
    }

    /// Whether a joint can be seen and touched.
    pub fn shows_joint(&self, joint: JointId) -> bool {
        if self.is_in_hidden_group(self.armature.name(joint)) {
            return false;
        }
        self.isolated().is_none_or(|starts| {
            let mut starts = starts.iter();
            starts.any(|start| self.leads_to(*start, joint))
        })
    }

    /// Whether the bone that leads to a joint shows.
    fn shows_bone(&self, joint: JointId) -> bool {
        if self.is_in_hidden_group(self.armature.name(joint)) {
            return false;
        }
        self.isolated().is_none_or(|starts| {
            starts.iter().any(|start| {
                // What leads to the start of a limb is inside of the body.
                let is_stub = joint == *start && self.is_start(*start);
                !is_stub && self.leads_to(*start, joint)
            })
        })
    }

    /// The hair and feathers to draw, where they are now.
    pub fn seen_hair(&self) -> Cow<'_, [Lock]> {
        if self.shows_all() {
            return self.all_hair();
        }
        // Those that are being pulled out come last, and are always in sight.
        let seen = |shown: &[Lock], which: &[Which]| -> Vec<Lock> {
            let which = which.iter().map(Some).chain(std::iter::repeat(None));
            let seen = shown.iter().zip(which);
            let seen = seen.filter(|(_, which)| which.is_none_or(|which| self.shows_lock(*which)));
            seen.map(|(lock, _)| lock.clone()).collect()
        };
        let hair = &self.hair;
        let mut all = seen(&hair.shown, &hair.which);
        all.extend(seen(&hair.plumes, &hair.plume_of));
        all.into()
    }

    /// Whether the skin that a lock of hair grows from shows. A row of feathers goes by the middle
    /// one, because the first ones of a wing are on the body.
    pub(super) fn shows_lock(&self, (stroke, side): Which) -> bool {
        self.shows_all() || {
            let roots = self.strokes[stroke][side].points();
            let root = roots.get(roots.len() / 2);
            let bone = root
                .into_iter()
                .flatten()
                .max_by(|a, b| a.weight.total_cmp(&b.weight));
            let joint = bone.and_then(|anchor| self.armature.find(&anchor.bone));
            joint.is_some_and(|joint| self.shows_bone(joint))
        }
    }

    /// Finds the limbs again after the creature has changed.
    pub(super) fn isolate_again(&mut self) {
        self.find_hidden();
        let Some(mut only) = self.isolated.take() else {
            return;
        };
        only.names.retain(|name| self.armature.find(name).is_some());
        let joints = only
            .names
            .iter()
            .filter_map(|name| self.armature.find(name));
        only.joints = joints.collect();
        // With none of them left, there is only the rest to show.
        self.isolated = Some(only).filter(|only| !only.joints.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::Vec3;

    use super::*;
    use crate::OrbitCamera;

    fn open(name: &str, text: &str) -> Studio {
        let file = format!("flesh-isolate-{name}-{}.flesh", std::process::id());
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, text).unwrap();
        let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        studio
    }

    const HAND: &str = "creature hand { anatomy {
        bone palm {
            points = [(0, 0, 0), (0, 0.4, 0)]
            radius = 0.15
        }
        bone thumb {
            parent = palm.points[1]
            points = [(0.2, 0, 0), (0.4, 0.1, 0), (0.6, 0.1, 0)]
            radius = 0.03
        }
        bone finger {
            parent = palm.points[0.2]
            points = [(0.2, 0, 0), (0.4, 0, 0), (0.6, 0, 0)]
            radius = 0.03
        }
    } }";

    #[test]
    fn the_pointer_goes_through_what_is_hidden() {
        let mut studio = open("hand", HAND);
        let joint = |studio: &Studio, name: &str| studio.armature.find(name).unwrap();
        let ray = -Vec3::Z;
        let [palm, finger] = [Vec3::new(0.0, 0.2, 5.0), Vec3::new(0.5, 0.08, 5.0)];
        let before = studio.seen().raycast(finger, ray).unwrap();
        assert!(studio.seen().raycast(palm, ray).is_some());
        assert!(!studio.isolate(&[]));
        assert!(studio.isolated().is_none());

        let first = joint(&studio, "finger.0");
        assert!(studio.isolate(&[first]));
        assert_eq!(studio.isolated(), Some(&[first][..]));
        assert!(studio.seen().raycast(palm, ray).is_none());
        // The finger is right where it was, and so is the rest of the creature.
        let now = studio.seen().raycast(finger, ray).unwrap();
        assert!(now.distance(before) < 1e-4);
        assert!(studio.flesh.raycast(palm, ray).is_some());
        let camera = OrbitCamera::framing(studio.flesh.bounding_sphere());
        let mark = |studio: &Studio, name: &str| {
            let at = studio.handles[studio.handle_named(name).unwrap()].position;
            studio.handle_near(&camera, camera.locate(at), 0.002)
        };
        assert!(mark(&studio, "finger.2").is_some());
        assert!(mark(&studio, "palm.1").is_none());

        // From a joint on, only what is beyond it shows.
        assert!(studio.isolate(&[joint(&studio, "finger.2"), joint(&studio, "thumb.2")]));
        assert_eq!(studio.seen().parts().len(), 2);

        // Taking the limb off brings the rest back.
        assert!(studio.isolate(&[first]));
        assert!(studio.delete_from(first));
        assert!(studio.isolated().is_none());
        assert!(studio.seen().raycast(palm, ray).is_some());
    }

    #[test]
    fn no_hidden_bone_lights_up_through_the_flesh_that_shows() {
        // The thick palm hides the one beside it, whose bone runs through its flesh.
        let text = HAND.replace(
            "(0.2, 0, 0), (0.4, 0, 0), (0.6, 0, 0)",
            "(0.02, 0, 0), (0.03, 0.3, 0)",
        );
        let mut studio = open("beside", &text.replace("radius = 0.03", "radius = 0.14"));
        let finger = studio.armature.find("finger.0").unwrap();
        assert!(studio.isolate(&[finger]));
        let own = studio.seen().parts()[0].posed.clone();
        for i in 0..40 {
            let from = Vec3::new(0.3 * (i as f32 / 20.0 - 1.0), 0.25, 5.0);
            if let Some(lit) = studio.bone_ends_under(from, -Vec3::Z) {
                assert_eq!(lit, [own.start(), own.end()]);
            }
            if let Some(held) = studio.handle_under(from, -Vec3::Z, false) {
                assert!(studio.handle_name(held).starts_with("finger."));
            }
        }
    }

    #[test]
    fn a_limb_alone_looks_as_it_does_on_the_body() {
        let text = include_str!("../../../../samples/arm.flesh");
        let mut studio = open("arm", text);
        let limbs = studio.handles.iter().enumerate();
        let limbs = limbs.filter_map(|(i, _)| studio.whole_limb(i));
        let mut limbs: Vec<JointId> = limbs.collect();
        limbs.dedup();
        assert!(limbs.len() > 3);
        for limb in limbs {
            assert!(studio.isolate(&[limb]) || studio.isolated().is_none());
            let Some(tip) = studio.limb_line(limb).last().map(|(_, tip)| *tip) else {
                continue;
            };
            // Where the whole creature has skin near the tip, so does the limb alone.
            let name = studio.armature.name(limb);
            for way in [Vec3::X, Vec3::Y, Vec3::Z, -Vec3::X, -Vec3::Y, -Vec3::Z] {
                let [whole, alone] = [&studio.flesh, studio.seen()].map(|flesh| {
                    let at = tip + 0.02 * way;
                    flesh.distance(at).value
                });
                // Something else may be close by.
                assert!(alone > whole - 2e-3, "{name} {way}: {whole} {alone}");
            }
            studio.show_all();
        }
    }

    #[test]
    fn a_divided_bone_shows_with_its_limb() {
        let hand = HAND.replacen(
            "radius = 0.03",
            "radius = 0.03\n            segments = [1, 1, 1]",
            1,
        );
        let mut studio = open("segments", &hand);
        studio.set_depth(crate::Anatomy::Bones);
        let count = |studio: &Studio, limb: &str| {
            let parts = studio.seen().parts().iter();
            parts.filter(|part| part.name.starts_with(limb)).count()
        };
        assert!(count(&studio, "thumb/") == 3 && count(&studio, "finger") > 0);
        let thumb = studio
            .armature
            .find("thumb.0")
            .or(studio.armature.find("thumb"));
        assert!(studio.isolate(&[thumb.unwrap()]));
        assert_eq!(count(&studio, "thumb/"), 3);
        assert_eq!(count(&studio, "finger"), 0);
        assert!(studio.seen().is_bones());
    }
}
