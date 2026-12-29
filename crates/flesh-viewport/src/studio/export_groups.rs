//! Export groups: parts that leave together, as a file of their own on the same skeleton.

use flesh_kernel::{JointId, Vec3};

use super::group::Part;
use super::{Studio, Tool};

/// What is not in any of them goes with the flesh or the bones, so they are taken.
const TAKEN: [&str; 2] = ["flesh", "bones"];

impl Studio {
    /// All of them, by name, with how many parts are in each. A limb counts as one.
    pub fn export_groups(&self) -> Vec<(String, usize)> {
        let mut groups: Vec<(String, usize)> = Vec::new();
        for part in self.parts_to_group() {
            let Some(group) = self.armature.export_layer(&part) else {
                continue;
            };
            match groups.iter_mut().find(|(name, _)| name == group) {
                Some((_, count)) => *count += 1,
                None => groups.push((group.to_owned(), 1)),
            }
        }
        groups.sort();
        groups
    }

    /// Everything that can be in a group. A limb is there with its first point.
    pub(super) fn parts_to_group(&self) -> Vec<String> {
        let mut limbs: Vec<&str> = Vec::new();
        let mut parts = Vec::new();
        for joint in &self.points {
            let name = self.armature.name(*joint);
            let limb = limb_of(name);
            if !limbs.contains(&limb) {
                limbs.push(limb);
                parts.push(name.to_owned());
            }
        }
        let plates = self.armature.plates().iter();
        parts.extend(plates.map(|plate| plate.name.to_string()));
        let heads = self.armature.heads().iter();
        parts.extend(heads.map(|head| head.name.to_string()));
        parts
    }

    /// The parts in hand that can go in a group: all that are selected, or else the limb of
    /// `handle` or the picked plate.
    fn parts_in_hand(&self, handle: Option<usize>) -> Vec<String> {
        let mut parts: Vec<String> = match self.group() {
            [] => {
                let plate = self.picked_plate().map(|plate| plate.name.to_string());
                let joint = handle.map(|handle| self.handle_name(handle).to_owned());
                plate.or(joint).into_iter().collect()
            }
            parts => parts
                .iter()
                .filter_map(|part| self.to_group(part))
                .collect(),
        };
        parts.retain(|part| {
            // Points on curves are not in the file.
            let joint = self.armature.find(part);
            joint.is_none_or(|joint| self.points.contains(&joint))
        });
        parts
    }

    fn to_group(&self, part: &Part) -> Option<String> {
        let name = match part {
            Part::Plate(name) => return Some(name.to_string()),
            Part::Joint(name) | Part::Limb(name) => name,
            // It is a part of the flesh that it lies in.
            Part::Strap(_) => return None,
        };
        // A limb can start in a joint of another one.
        let first = self.limb_handle(name)?;
        Some(self.handle_name(first).to_owned())
    }

    /// The group that what is in hand is in: `None` if nothing is in hand, and nothing in it
    /// if the parts are in none, or in several.
    pub fn export_group(&self, handle: Option<usize>) -> Option<Option<String>> {
        let parts = self.parts_in_hand(handle);
        let mut groups = parts.iter().map(|part| self.armature.export_layer(part));
        let first = groups.next()?;
        let is_same = groups.all(|group| group == first);
        Some(first.filter(|_| is_same).map(str::to_owned))
    }

    /// Puts what is in hand in a group, and makes it if there is none with that name. An
    /// empty name takes it out. The other side goes along if the mirror is on. It is one step to
    /// undo. Returns why it cannot be done, if so.
    pub fn put_in_export_group(
        &mut self,
        handle: Option<usize>,
        label: &str,
    ) -> Result<(), &'static str> {
        let group = name_for(label);
        if group.is_empty() && !label.trim().is_empty() {
            return Err("The name of a group needs a letter.");
        }
        if TAKEN.contains(&&*group) {
            return Err("Bones and flesh have files of their own. Pick another name.");
        }
        let mut parts = self.parts_in_hand(handle);
        let twins = parts.iter().filter_map(|part| self.other(part));
        let twins: Vec<_> = twins.map(|twin| twin.to_string()).collect();
        parts.extend(twins);
        parts.sort();
        parts.dedup();
        let group = Some(&*group).filter(|group| !group.is_empty());
        let mut parts: Vec<&str> = parts.iter().map(|part| &**part).collect();
        parts.retain(|part| self.armature.export_layer(part) != group);
        let Some(root) = self.points.first().copied().filter(|_| !parts.is_empty()) else {
            return Ok(());
        };
        let mut grab = self.hold(root, Tool::Stretch, Vec3::ZERO, Vec3::Z);
        grab.moved = true;
        if let Some(document) = &mut self.document {
            let changed = document.set_export(&parts, group);
            let armature = document.build().armature.filter(|_| changed);
            let Some(armature) = armature else {
                document.cancel();
                return Err("Something in the creature's file keeps this from changing.");
            };
            self.armature = armature;
        } else {
            for part in parts {
                for joint in self.joints_of(part) {
                    let name = self.armature.name(joint).to_owned();
                    self.armature.set_export_layer(&name, group);
                }
                self.armature.set_export_layer(part, group);
            }
        }
        self.grab = Some(grab);
        self.repose();
        self.drop_joint();
        Ok(())
    }

    /// The joints of the limb that a point is in. None for other parts.
    fn joints_of(&self, part: &str) -> Vec<JointId> {
        if self.armature.find(part).is_none() {
            return Vec::new();
        }
        let points = self.points.iter().copied();
        let is_in = |joint: &JointId| limb_of(self.armature.name(*joint)) == limb_of(part);
        points.filter(is_in).collect()
    }

    /// Selects everything in a group, as if it was clicked.
    pub fn pick_export_group(&mut self, group: &str) -> bool {
        let parts = self.parts_to_group().into_iter();
        let parts = parts.filter(|part| self.armature.export_layer(part) == Some(group));
        let parts = parts.filter_map(|part| match self.armature.find(&part) {
            Some(joint) => {
                let handle = self.handles.iter().position(|h| h.joint == joint)?;
                let first = self.whole_limb(handle)?;
                Some(Part::Limb(self.armature.name(first).into()))
            }
            None => {
                let mut plates = self.armature.plates().iter();
                let plate = plates.find(|plate| *plate.name == *part)?;
                Some(Part::Plate(plate.name.clone()))
            }
        });
        let parts: Vec<_> = parts.collect();
        self.group = parts;
        !self.group.is_empty()
    }
}

fn limb_of(joint: &str) -> &str {
    joint.split_once('.').map_or(joint, |(limb, _)| limb)
}

/// A group's name in the file. Files are named after it too.
fn name_for(label: &str) -> String {
    let plain = |c: char| {
        if c.is_ascii_alphanumeric() {
            c.to_ascii_lowercase()
        } else {
            ' '
        }
    };
    let words: String = label.chars().map(plain).collect();
    let name = words.split_whitespace().collect::<Vec<_>>().join("_");
    name.trim_start_matches(|c: char| !c.is_ascii_lowercase())
        .to_owned()
}

/// A group's name for the artist.
pub fn label_of(group: &str) -> String {
    group.replace('_', " ")
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    const BEAST: &str = include_str!("../../tests/fixtures/beast.flesh");

    #[test]
    fn parts_go_in_a_group_together_and_come_out_again() {
        let folder = std::env::temp_dir().join(format!("flesh_groups_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, BEAST).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let before = studio.contents();
        assert!(studio.export_groups().is_empty());
        assert_eq!(studio.export_group(None), None);

        // A limb with a twin, and a plate.
        let twin = |studio: &Studio, i: &usize| studio.other(studio.handle_name(*i)).is_some();
        let mut handles = 0..studio.handles().len();
        let sided = handles.find(|i| twin(&studio, i) && studio.whole_limb(*i).is_some());
        let sided = sided.unwrap();
        assert_eq!(studio.export_group(Some(sided)), Some(None));
        assert!(studio.put_in_export_group(Some(sided), "Bones").is_err());
        assert!(studio.put_in_export_group(Some(sided), "12").is_err());
        studio
            .put_in_export_group(Some(sided), "Hard Resin!")
            .unwrap();
        assert_eq!(studio.export_groups(), [("hard_resin".to_owned(), 2)]);
        assert_eq!(
            studio.export_group(Some(sided)),
            Some(Some("hard_resin".to_owned()))
        );
        let plate = studio.armature.plates()[0].name.clone();
        studio.group = vec![Part::Plate(plate.clone())];
        studio.put_in_export_group(None, "hard resin").unwrap();
        let count = 3 + usize::from(studio.other(&plate).is_some());
        assert_eq!(studio.export_groups()[0].1, count);

        // Out of sight it is out of the way too, and still in the export.
        let there = |studio: &Studio| {
            let seen = studio.seen();
            (seen.parts().len(), seen.plate(&plate).is_some())
        };
        let (all, joint) = (there(&studio), studio.handles()[sided].joint);
        assert!(all.1 && studio.shows_joint(joint));
        let whole = studio.contents();
        assert!(studio.hide_group("hard_resin", true));
        let left = there(&studio);
        assert!(left.0 < all.0 && !left.1 && !studio.shows_joint(joint));
        assert_eq!(studio.hidden_groups(), ["hard_resin"]);
        assert_eq!(studio.contents(), whole);
        assert_eq!(studio.flesh().parts().len(), all.0);
        // It stays hidden through edits, until nothing is in it.
        studio.undo();
        assert!(there(&studio).1 && !studio.shows_joint(joint));
        studio.redo();
        assert_eq!(there(&studio), left);
        assert!(studio.hide_group("hard_resin", false));
        assert_eq!(there(&studio), all);

        // It is in the file, and all of it can be picked.
        studio.save().unwrap();
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.export_groups()[0].1, count);
        assert!(again.pick_export_group("hard_resin"));
        assert_eq!(again.group().len(), count);
        again.put_in_export_group(None, "").unwrap();
        assert!(again.export_groups().is_empty());
        assert_eq!(again.contents(), before);
        again.undo();
        assert_eq!(again.export_groups()[0].1, count);

        studio.undo();
        studio.undo();
        assert_eq!(studio.contents(), before);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
