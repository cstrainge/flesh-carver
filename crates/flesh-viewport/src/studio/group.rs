use std::sync::Arc;

use flesh_creature::Document;
use flesh_kernel::{Field, Follow, JointId, Pattern, Plate, Strap, Vec3};

use super::{
    Body, Change, Studio,
    carry::Carry,
    group_gizmo::GroupGrip,
    muscle_groups::{pattern_of, put_ends, thickened},
    select::SHAKE,
    stretch_file,
};
use crate::OrbitCamera;

/// Something that can be selected together with others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// A plate or a rib.
    Plate(Arc<str>),
    Joint(Arc<str>),
    /// A whole limb, by the joint that it starts at.
    Limb(Arc<str>),
    /// A strung muscle. Several of them without anything else are not a group, but have a
    /// selection of their own, see [`Studio::muscles`].
    Strap(Arc<str>),
}

/// A strung muscle in the hand, together with other things.
pub(super) struct GroupMuscle {
    strap: Strap,
    /// The only end that moves, if a joint brings the other one along.
    end: Option<usize>,
    pub(super) pattern: Pattern,
    carry: Carry,
    /// How much thicker it is now.
    pub(super) factor: f32,
}

/// Several parts in the hand.
pub(super) struct GroupGrab {
    pub(super) before: Body,
    text: Option<String>,
    /// The one that the pointer took hold of. `None` if that was the gizmo.
    held: Option<Part>,
    pub(super) joints: Vec<JointId>,
    /// Every plate that no joint brings along, and from the pointer to its middle.
    pub(super) plates: Vec<(Arc<str>, Pattern, [f32; 2])>,
    /// The body without plates, to drag them over.
    pub(super) skin: Field,
    /// Every muscle that joints don't bring along with both ends, and the body without
    /// muscles, to drag them over.
    pub(super) muscles: Vec<GroupMuscle>,
    pub(super) under_muscles: Option<Field>,
    /// Where the pointer was, on the image and in the plane that joints slide in.
    pub(super) from: [f32; 2],
    start: Vec3,
    facing: Vec3,
    pub(super) has_moved: bool,
    /// What of the gizmo is held, if that is.
    pub(super) grip: Option<GroupGrip>,
}

impl Studio {
    /// The parts that are selected together. Empty if it is only one.
    pub fn group(&self) -> &[Part] {
        &self.group
    }

    pub fn ungroup(&mut self) {
        self.group.clear();
    }

    /// The plate at a point of the image, or else the joint with its mark there.
    pub fn part_at(&self, camera: &OrbitCamera, at: [f32; 2], reach: Option<f32>) -> Option<Part> {
        if let Some(plate) = self.plate_near(camera, at) {
            return Some(Part::Plate(plate));
        }
        let handle = self.handle_near(camera, at, reach?)?;
        Some(Part::Joint(self.handle_name(handle).into()))
    }

    /// The whole limb whose flesh is at a point of the image.
    pub fn whole_limb_at(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<Part> {
        let handle = self.handle_under(camera.eye(), camera.ray(at[0], at[1]), false)?;
        let first = self.whole_limb(handle)?;
        Some(Part::Limb(self.armature.name(first).into()))
    }

    /// The first joint of each whole limb that is selected, in the order of the clicks.
    pub fn group_limbs(&self) -> Vec<JointId> {
        let limbs = self.group.iter().filter_map(|part| match part {
            Part::Limb(name) => self.armature.find(name),
            _ => None,
        });
        limbs.collect()
    }

    /// The joint of a limb to select for all of it. The first has no mark of its own if the
    /// limb starts in another joint.
    pub fn limb_handle(&self, first: &str) -> Option<usize> {
        let mut names = self
            .after_start(first)
            .map(|joint| self.armature.name(joint));
        let own = self.handle_named(first);
        own.or_else(|| names.find_map(|name| self.handle_named(name)))
    }

    /// The joints of a limb after the one that it starts at, by that one.
    pub(super) fn after_start(&self, first: &str) -> impl Iterator<Item = JointId> {
        let limb = first.rsplit_once('.').map_or(first, |(limb, _)| limb);
        (1..).map_while(move |i| self.armature.find(&format!("{limb}.{i}")))
    }

    /// Adds a part to those that are selected, or takes it out. `last` is the one that
    /// was selected on its own. If there is only one in the end, returns that.
    pub fn toggle_part(&mut self, part: Part, last: Option<Part>) -> Option<Part> {
        if self.group.is_empty() {
            self.group.extend(last);
        }
        match self.group.iter().position(|other| *other == part) {
            Some(i) => {
                self.group.remove(i);
            }
            None => self.group.push(part),
        }
        self.lone_part()
    }

    /// Adds a strung muscle and those that belong together with it to what is selected, or
    /// takes them out. `last` is as for [`toggle_part`](Self::toggle_part).
    pub fn toggle_muscles_too(&mut self, name: &str, last: Option<Part>) -> Option<Part> {
        if self.group.is_empty() {
            self.group.extend(last);
        }
        let mates: Vec<_> = self.mates(name).into_iter().map(Part::Strap).collect();
        if self.group.contains(&Part::Strap(name.into())) {
            self.group.retain(|part| !mates.contains(part));
        } else {
            self.group.extend(mates);
        }
        self.lone_part()
    }

    /// Makes the selected muscles a part of the group, so that other things can join them.
    pub fn group_muscles(&mut self) {
        let muscles = self.muscles().to_vec();
        self.group.extend(muscles.into_iter().map(Part::Strap));
        self.picked_strap = None;
    }

    /// If nothing but muscles is left in the group, selects them the way that muscles are
    /// on their own. Returns false if there is anything else.
    pub fn ungroup_muscles(&mut self) -> bool {
        let names = self.group.iter().map(|part| match part {
            Part::Strap(name) => Some(name.clone()),
            _ => None,
        });
        let Some(names) = names.collect::<Option<Vec<_>>>() else {
            return false;
        };
        if names.is_empty() {
            return false;
        }
        self.group.clear();
        self.picked = None;
        self.picked_strap = names.last().cloned();
        self.picked_muscles = names;
        true
    }

    /// Selects all plates and joints in a box on the image, given by two corners. A limb
    /// that is in it from its second joint on counts as a whole, and a strung muscle is
    /// selected if all of it is in there. If there is only one part,
    /// returns that. Without joints, limbs and plates are all there is.
    pub fn select_box(
        &mut self,
        camera: &OrbitCamera,
        corners: [[f32; 2]; 2],
        with_joints: bool,
    ) -> Option<Part> {
        let [a, b] = corners;
        let forward = camera.axes()[2];
        let is_in = |p: Vec3| {
            let at = camera.locate(p);
            (p - camera.eye()).dot(forward) > 0.0
                && (0..2).all(|i| at[i] >= a[i].min(b[i]) && at[i] <= a[i].max(b[i]))
        };
        let plates = self.seen().plates().iter();
        let plates = plates.filter(|plate| !plate.is_limb && is_in(plate.origin));
        let plates = plates.map(|plate| Part::Plate(plate.name.clone()));
        let shown = self.handles.iter().enumerate();
        let shown = shown.filter(|(_, handle)| self.shows_joint(handle.joint));
        let shown: Vec<_> = shown.collect();
        let mut limbs: Vec<JointId> = Vec::new();
        for (i, _) in &shown {
            if let Some(first) = self.whole_limb(*i)
                && !limbs.contains(&first)
            {
                limbs.push(first);
            }
        }
        limbs.retain(|first| {
            let beyond: Vec<_> = self.after_start(self.armature.name(*first)).collect();
            let mut own = shown
                .iter()
                .filter(|(_, h)| beyond.contains(&h.joint))
                .peekable();
            own.peek().is_some() && own.all(|(_, handle)| is_in(handle.position))
        });
        let is_loose = |i: usize| {
            self.whole_limb(i)
                .is_none_or(|first| !limbs.contains(&first))
        };
        let joints = shown
            .iter()
            .filter(|(i, handle)| with_joints && is_in(handle.position) && is_loose(*i));
        let joints = joints.map(|(i, _)| Part::Joint(self.handle_name(*i).into()));
        let whole = limbs.iter();
        let whole = whole.map(|first| Part::Limb(self.armature.name(*first).into()));
        let straps = self.armature.straps().iter().filter(|strap| {
            let line = self.strap_line(&strap.name);
            !line.is_empty() && line.into_iter().all(is_in) && self.shows_strap(&strap.name)
        });
        let straps = straps.map(|strap| Part::Strap(strap.name.clone()));
        self.group = plates.chain(joints).chain(whole).chain(straps).collect();
        self.lone_part()
    }

    /// Whether a strung muscle is not hidden.
    fn shows_strap(&self, name: &str) -> bool {
        let start = format!("{name}/strap/");
        let mut parts = self.seen().parts().iter();
        parts.any(|part| part.name.starts_with(&start))
    }

    fn lone_part(&mut self) -> Option<Part> {
        match self.group.len() {
            1 => self.group.pop(),
            _ => None,
        }
    }

    /// Points to show where the selected parts are: the edge of a plate, one point for a
    /// joint, or the line along a limb.
    pub fn group_marks(&self) -> Vec<Vec<Vec3>> {
        let mark = |part: &Part| match part {
            Part::Plate(name) => {
                let plate = self.flesh().plate(name)?;
                let rim = plate.holes.first().copied().unwrap_or(plate.path.len());
                let path = plate.path[..rim].iter();
                let mut edge: Vec<_> = path.map(|p| plate.outside(plate.on_sheet(*p))).collect();
                if !plate.is_rod {
                    edge.extend(edge.first().copied());
                }
                Some(edge)
            }
            Part::Joint(name) => {
                let handle = self.handle_named(name)?;
                Some(vec![self.handles[handle].position])
            }
            Part::Limb(name) => {
                let line = self.limb_line(self.armature.find(name)?);
                Some(line.into_iter().map(|(_, at)| at).collect())
            }
            Part::Strap(name) => Some(self.strap_line(name)),
        };
        self.group.iter().filter_map(mark).collect()
    }

    /// The selected parts with `first` in front. While both sides do the same, only one
    /// of each pair is here, because the other goes by that.
    pub(super) fn leaders(&self, first: Option<&Part>) -> Vec<Part> {
        let rest = self.group.iter().filter(|part| Some(*part) != first);
        let mut leaders: Vec<Part> = Vec::new();
        for part in first.into_iter().chain(rest) {
            let twin = match part {
                Part::Plate(name) => self.other(name).map(Part::Plate),
                Part::Joint(name) => self.other(name).map(Part::Joint),
                Part::Limb(name) => self.other(name).map(Part::Limb),
                Part::Strap(name) => self.other(name).map(Part::Strap),
            };
            if twin.is_none_or(|twin| !leaders.contains(&twin)) {
                leaders.push(part.clone());
            }
        }
        leaders
    }

    /// Takes hold of all selected parts by one of them. Returns false if none of them is
    /// here.
    pub fn group_press(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: Option<f32>) -> bool {
        let marked = self.part_at(camera, at, reach);
        let marked = marked.filter(|part| self.group.contains(part));
        let limb = || {
            self.whole_limb_at(camera, at)
                .filter(|part| self.group.contains(part))
        };
        let muscle = || {
            let name = self.strap_under(camera.eye(), camera.ray(at[0], at[1]))?;
            Some(Part::Strap(name)).filter(|part| self.group.contains(part))
        };
        let Some(held) = marked.or_else(muscle).or_else(limb) else {
            return false;
        };
        let facing = camera.axes()[2];
        let start = match &held {
            Part::Plate(name) => self.flesh().plate(name).map(|plate| plate.origin),
            Part::Joint(name) => {
                let handle = self.handle_named(name);
                handle.map(|handle| self.handles[handle].position)
            }
            // The place on it that the pointer is on.
            Part::Limb(_) | Part::Strap(_) => {
                self.seen().raycast(camera.eye(), camera.ray(at[0], at[1]))
            }
        };
        let start = start.and_then(|on| in_plane(camera, at, on, facing));
        let Some(start) = start else {
            return false;
        };
        let grab = self.hold_group(camera, at, Some(held), start);
        self.take_hold(grab);
        true
    }

    /// Everything that a drag of the group needs. `start` is where the pointer is in the
    /// world.
    pub(super) fn hold_group(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        held: Option<Part>,
        start: Vec3,
    ) -> GroupGrab {
        let leaders = self.leaders(held.as_ref());
        let mut joints: Vec<_> = leaders
            .iter()
            .flat_map(|part| match part {
                Part::Joint(name) => self.armature.find(name).into_iter().collect(),
                Part::Limb(name) => self.after_start(name).collect(),
                Part::Plate(_) | Part::Strap(_) => Vec::new(),
            })
            .filter(|joint| self.points.contains(joint))
            .collect();
        // What others hang from goes first.
        joints.sort_by_key(|joint| self.depth_of(*joint));

        // Its bone may come along with a joint, on either side.
        let twins: Vec<_> = joints
            .iter()
            .filter_map(|joint| self.other(self.armature.name(*joint)))
            .filter_map(|twin| self.armature.find(&twin))
            .collect();
        let is_carried = |home: &str| {
            let home = self.armature.find(home);
            home.is_some_and(|home| {
                let mut moving = joints.iter().chain(&twins);
                moving.any(|joint| self.leads_to(*joint, home))
            })
        };
        let plates = leaders.iter().filter_map(|part| {
            let Part::Plate(name) = part else {
                return None;
            };
            let plate = self
                .plate_named(name)
                .filter(|plate| !is_carried(&plate.home))?;
            let pattern = Pattern::of(&self.armature, self.flesh(), plate)?;
            let [x, y] = camera.locate(self.flesh().in_pose(pattern.middle()));
            Some((name.clone(), pattern, [x - at[0], y - at[1]]))
        });
        let plates = plates.collect();
        let straps: Vec<_> = leaders
            .iter()
            .filter_map(|part| match part {
                Part::Strap(name) => self.strap_named(name),
                _ => None,
            })
            .collect();
        let under_muscles = (!straps.is_empty())
            .then(|| self.without_straps())
            .flatten();
        let muscles = under_muscles.iter().flat_map(|skin| {
            straps.iter().filter_map(|strap| {
                let end = match [0, 1].map(|end| is_carried(&strap.ends[end].home)) {
                    [true, true] => return None,
                    [true, false] => Some(1),
                    [false, true] => Some(0),
                    [false, false] => None,
                };
                let strap = (*strap).clone();
                let pattern = pattern_of(skin, std::slice::from_ref(&strap), end, None)?;
                let middle = skin.in_pose(pattern.middle());
                Some(GroupMuscle {
                    carry: Carry::new(skin, camera, middle, at),
                    strap,
                    end,
                    pattern,
                    factor: 1.0,
                })
            })
        });
        let muscles = muscles.collect();
        GroupGrab {
            before: self.body(),
            text: self.document.as_ref().map(|document| document.text()),
            held,
            joints,
            plates,
            skin: self.flesh().bare(),
            muscles,
            under_muscles,
            from: at,
            start,
            facing: camera.axes()[2],
            has_moved: false,
            grip: None,
        }
    }

    pub(super) fn depth_of(&self, joint: JointId) -> usize {
        std::iter::successors(Some(joint), |joint| self.armature.parent_of(*joint)).count()
    }

    /// Moves everything that [`group_press`](Self::group_press) took hold of. Joints go
    /// as far as the pointer does, and plates slide over the skin.
    pub fn group_drag(&mut self, camera: &OrbitCamera, at: [f32; 2], follow: Follow) {
        let Some(mut grab) = self.in_hand.take::<GroupGrab>() else {
            return;
        };
        if let Some(held) = grab.grip.take() {
            grab.grip = Some(self.group_grip_drag(&mut grab, held, at, follow));
            self.take_hold(grab);
            return;
        }
        let away = (at[0] - grab.from[0]).hypot(at[1] - grab.from[1]);
        grab.has_moved |= away > SHAKE;
        if grab.has_moved
            && let Some(now) = in_plane(camera, at, grab.start, grab.facing)
        {
            let by = now - grab.start;
            let goals = self.carried_by(&grab, by, follow);
            self.move_joints(&grab, &goals, follow);
            for (_, pattern, hold) in &mut grab.plates {
                let ray = camera.ray(at[0] + hold[0], at[1] + hold[1]);
                // Off the body, it waits at the edge.
                if let Some(hit) = grab.skin.raycast(camera.eye(), ray) {
                    pattern.slide_to(&grab.skin, grab.skin.at_rest(hit));
                }
            }
            if let Some(skin) = &grab.under_muscles {
                for muscle in &mut grab.muscles {
                    let to = skin.at_rest(muscle.carry.to(skin, camera, at, false));
                    muscle.pattern.slide_to(skin, to);
                }
            }
            self.lay_group(&grab, !goals.is_empty());
        }
        self.take_hold(grab);
    }

    /// Puts the plates and muscles where their patterns are, and shows how the group is now.
    /// `too` tells if anything else moves in the same drag.
    pub(super) fn lay_group(&mut self, grab: &GroupGrab, too: bool) {
        let laid = |(name, pattern, _): &(Arc<str>, Pattern, [f32; 2])| {
            let old = self.plate_named(name)?;
            let laid = pattern.laid(&grab.before.armature, &grab.skin)?;
            Some(Plate {
                home: laid.home,
                along: laid.along,
                outline: laid.outline,
                lift: laid.lift,
                ..old.clone()
            })
        };
        let plates: Vec<_> = grab.plates.iter().filter_map(laid).collect();
        let muscles = self.laid_with_group(grab);
        if plates.is_empty() {
            if muscles.is_empty() {
                self.repose();
            } else if !too && let Some(document) = &mut self.document {
                // Letting go puts them in the file, as a part of this drag.
                document.start_over();
            }
        } else if too {
            self.set_plates_too(plates);
        } else {
            self.set_plates(plates);
        }
        if !muscles.is_empty() {
            self.show_muscles(&muscles);
        }
    }

    fn laid_with_group(&self, grab: &GroupGrab) -> Vec<Strap> {
        let Some(skin) = &grab.under_muscles else {
            return Vec::new();
        };
        let laid = grab.muscles.iter().map(|muscle| {
            let mut strap = [thickened(&muscle.strap, muscle.factor)];
            put_ends(skin, &mut strap, &muscle.pattern, muscle.end);
            let [strap] = strap;
            strap
        });
        laid.collect()
    }

    /// Writes the muscles of a group down as they are now, on both sides.
    fn keep_group_muscles(&mut self, grab: &GroupGrab) {
        let mut names: Vec<_> = grab.muscles.iter().map(|m| m.strap.name.clone()).collect();
        let twins: Vec<_> = names.iter().filter_map(|name| self.other(name)).collect();
        names.extend(twins);
        let straps = names.iter().filter_map(|name| self.strap_named(name));
        let straps: Vec<_> = straps.cloned().collect();
        if let Some(document) = &mut self.document {
            for strap in &straps {
                document.also(|document| document.set_strap(strap));
            }
        }
    }

    /// Where the joints of a group go if all of it moves by this much. Those that another
    /// one brings along are left out.
    pub(super) fn carried_by(
        &self,
        grab: &GroupGrab,
        by: Vec3,
        follow: Follow,
    ) -> Vec<(JointId, Vec3)> {
        let first = &grab.before.armature;
        let is_brought = |joint: JointId| {
            let mut above = std::iter::successors(first.parent_of(joint), |j| first.parent_of(*j));
            follow == Follow::Limb && above.any(|joint| grab.joints.contains(&joint))
        };
        let places = first.joints(&self.pose).into_iter();
        let places = places.filter(|(joint, _)| grab.joints.contains(joint));
        let mut goals: Vec<_> = places
            .filter(|(joint, _)| !is_brought(*joint))
            .map(|(joint, place)| (joint, place + by))
            .collect();
        goals.sort_by_key(|(joint, _)| grab.joints.iter().position(|other| other == joint));
        goals
    }

    /// Moves joints to these places in the pose, one after the other, from where they were
    /// when the group was grabbed.
    pub(super) fn move_joints(
        &mut self,
        grab: &GroupGrab,
        goals: &[(JointId, Vec3)],
        follow: Follow,
    ) {
        if goals.is_empty() {
            return;
        }
        let mut armature = grab.before.armature.clone();
        let mirror = self.mirror;
        if let Some(document) = &mut self.document {
            document.start_over();
        }
        for (joint, to) in goals {
            if let Some(document) = &mut self.document {
                let moved = document.also(|document| {
                    let body = (&armature, &self.pose);
                    stretch_file(document, body, (*joint, *to), None, follow, mirror)
                });
                armature = moved.unwrap_or(armature);
            } else {
                armature.move_joint(&self.pose, *joint, *to, follow);
            }
        }
        self.armature = armature;
    }

    /// Lets go. The whole drag is one step to undo. If it was only a click, returns the
    /// part that it was on, to select that alone.
    pub fn group_release(&mut self) -> Option<Part> {
        let grab = self.in_hand.take::<GroupGrab>()?;
        if !grab.has_moved {
            if grab.held.is_some() {
                self.group.clear();
            }
            return grab.held;
        }
        self.keep_group_muscles(&grab);
        let mut is_rounded = false;
        if let Some(document) = &mut self.document {
            let has_changed = grab.text != Some(document.text());
            is_rounded = document.release() || !grab.muscles.is_empty();
            if !has_changed {
                return None;
            }
        }
        if let Some(held) = grab.grip {
            self.remember_bones(grab.before, held.pose, held.strokes);
        } else {
            self.changes
                .push((self.strokes.len(), Change::Shape(grab.before)));
            self.undone.clear();
        }
        if is_rounded {
            self.rebuild();
        }
        None
    }

    /// Takes all selected parts off, in one step to undo. Limbs close up around their
    /// joints. Returns false if some had to stay.
    pub fn delete_group(&mut self) -> bool {
        self.drop_joint();
        let before = self.whole();
        let changes = self.changes.len();
        let steps = self.document.as_ref().map_or(0, Document::steps);
        let mut leaders = self.leaders(None);
        // From the ends of the limbs back, or the names of the others would change.
        leaders.sort_by_key(|part| match part {
            Part::Plate(_) | Part::Strap(_) => 0,
            Part::Joint(name) | Part::Limb(name) => {
                let depth = self.armature.find(name).map_or(0, |j| self.depth_of(j));
                -(depth as isize)
            }
        });
        self.group.clear();
        let mut all = true;
        for part in leaders {
            all &= match part {
                Part::Plate(name) => self.plate_delete(&name),
                // It may be gone already, with a limb that it held on to.
                Part::Strap(name) => self.strap_named(&name).is_none() || self.strap_delete(&name),
                Part::Joint(name) => match self.handle_named(&name) {
                    Some(handle) => self.dissolve(handle),
                    None => true,
                },
                Part::Limb(name) => match self.armature.find(&name) {
                    Some(first) => self.delete_from(first),
                    None => true,
                },
            };
        }
        if self.changes.len() > changes + 1 {
            self.changes.truncate(changes);
            let change = Change::Slider(Box::new(before));
            self.changes.push((self.strokes.len(), change));
            if let Some(document) = &mut self.document {
                document.as_one_step(steps);
            }
        }
        all
    }
}

/// Where a ray through the image meets the plane through a point that faces the camera.
fn in_plane(camera: &OrbitCamera, at: [f32; 2], on: Vec3, facing: Vec3) -> Option<Vec3> {
    let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
    let t = (on - eye).dot(facing) / ray.dot(facing);
    (t.is_finite() && t > 0.0).then(|| eye + ray * t)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use flesh_creature::Document;

    use super::*;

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

    fn hand(name: &str) -> (Studio, OrbitCamera) {
        let file = format!("flesh-group-{name}-{}.flesh", std::process::id());
        let path = std::env::temp_dir().join(file);
        fs::write(&path, HAND).unwrap();
        let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        fs::remove_file(&path).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera)
    }

    fn joint(name: &str) -> Part {
        Part::Joint(name.into())
    }

    fn place(studio: &Studio, name: &str) -> Vec3 {
        studio.handles[studio.handle_named(name).unwrap()].position
    }

    fn oval(studio: &mut Studio, camera: &OrbitCamera, middle: Vec3) {
        let at = |i: usize| {
            let (sin, cos) = (i as f32 * 0.063).sin_cos();
            camera.locate(middle + Vec3::new(0.04 * cos, 0.04 * sin, 0.0))
        };
        assert!(studio.plate_draw(camera, at(0)));
        (1..100).for_each(|i| studio.plate_drag(camera, at(i)));
        studio.plate_release();
    }

    fn drag(studio: &mut Studio, camera: &OrbitCamera, name: &str, by: Vec3, follow: Follow) {
        let from = place(studio, name);
        assert!(studio.group_press(camera, camera.locate(from), Some(0.01)));
        for i in 1..=5 {
            let to = camera.locate(from + by * (i as f32 / 5.0));
            studio.group_drag(camera, to, follow);
        }
        assert_eq!(studio.group_release(), None);
    }

    #[test]
    fn clicks_add_parts_and_take_them_out() {
        let (mut studio, camera) = hand("clicks");
        let [a, b] = ["thumb.2", "finger.2"].map(joint);
        assert_eq!(studio.toggle_part(b.clone(), Some(a.clone())), None);
        assert_eq!(studio.group(), [a.clone(), b.clone()]);
        // A plain click on one of them selects only that.
        let at = camera.locate(place(&studio, "finger.2"));
        assert!(studio.group_press(&camera, at, Some(0.01)));
        assert_eq!(studio.group_release(), Some(b.clone()));
        assert!(studio.group().is_empty());
        studio.toggle_part(b.clone(), Some(a.clone()));
        assert_eq!(studio.toggle_part(b, None), Some(a));
        // A box around everything beyond the palm.
        let corners = [Vec3::new(0.15, -0.2, 0.0), Vec3::new(0.7, 0.7, 0.0)];
        let corners = corners.map(|p| camera.locate(p));
        assert_eq!(studio.select_box(&camera, corners, true), None);
        assert_eq!(studio.group_limbs().len(), 2);
        assert_eq!(studio.group().len(), 2);
        assert_eq!(studio.group_marks().len(), 2);
    }

    #[test]
    fn whole_fingers_move_together_in_one_step() {
        let (mut studio, camera) = hand("fingers");
        let names = ["thumb.1", "thumb.2", "finger.1", "finger.2"];
        let before = names.map(|name| place(&studio, name));
        let (thumb, palm) = (place(&studio, "thumb.0"), place(&studio, "palm.1"));
        // The tip of the thumb comes along with its middle, and not twice as far.
        studio.group = names[..3].iter().map(|name| joint(name)).collect();
        let by = Vec3::new(0.05, 0.08, 0.0);
        drag(&mut studio, &camera, "finger.1", by, Follow::Limb);
        for (name, old) in names.iter().zip(before) {
            assert!(place(&studio, name).distance(old + by) < 2e-3, "{name}");
        }
        assert!(place(&studio, "thumb.0").distance(thumb) < 1e-4);
        assert!(place(&studio, "palm.1").distance(palm) < 1e-4);
        studio.undo();
        for (name, old) in names.iter().zip(before) {
            assert!(place(&studio, name).distance(old) < 1e-4, "{name}");
        }
        assert!(!studio.can_undo());

        // With the rest of the limb left behind, only what is selected goes.
        drag(&mut studio, &camera, "finger.1", by, Follow::Nothing);
        for (i, (name, old)) in names.iter().zip(before).enumerate() {
            let to = if i < 3 { old + by } else { old };
            assert!(place(&studio, name).distance(to) < 2e-3, "{name}");
        }
    }

    #[test]
    fn plates_slide_along_with_joints_or_ride_on_them() {
        let (mut studio, camera) = hand("plates");
        oval(&mut studio, &camera, Vec3::new(0.0, 0.1, 0.0));
        oval(&mut studio, &camera, Vec3::new(0.0, 0.3, 0.0));
        let middles = |studio: &Studio| -> Vec<Vec3> {
            let plates = studio.flesh.plates().iter();
            plates.map(|plate| plate.origin).collect()
        };
        let old = middles(&studio);
        let tip = place(&studio, "finger.2");
        studio.group = vec![
            Part::Plate("plate1".into()),
            Part::Plate("plate2".into()),
            joint("finger.2"),
        ];
        let by = Vec3::new(0.0, -0.05, 0.0);
        drag(&mut studio, &camera, "finger.2", by, Follow::Limb);
        assert!(place(&studio, "finger.2").distance(tip + by) < 2e-3);
        for (old, new) in old.iter().zip(middles(&studio)) {
            assert!(new.distance(*old + by) < 0.012, "{old} {new}");
        }
        studio.undo();
        assert!(place(&studio, "finger.2").distance(tip) < 1e-4);
        assert!(middles(&studio)[0].distance(old[0]) < 1e-4);

        assert!(studio.delete_group());
        assert!(studio.flesh.plates().is_empty());
        assert!(studio.handle_named("finger.2").is_none());
        assert!(studio.handle_named("finger.1").is_some());
    }

    #[test]
    fn a_pair_that_is_mirrored_moves_once() {
        let (mut studio, camera) = hand("pair");
        studio.set_mirror(true);
        assert!(studio.copy_across("thumb.1").is_some());
        let twin = studio.other("thumb.2").or(studio.other("thumb_left.2"));
        let twin = twin.unwrap();
        let own = studio.other(&twin).unwrap();
        let old = [&own, &twin].map(|name| place(&studio, name));
        studio.group = vec![Part::Joint(own.clone()), Part::Joint(twin.clone())];
        let by = Vec3::new(0.05, 0.05, 0.0);
        // Whichever is in the hand goes with the hand.
        drag(&mut studio, &camera, &twin, by, Follow::Limb);
        assert!(place(&studio, &twin).distance(old[1] + by) < 2e-3);
        let flipped = Vec3::new(-by.x, by.y, by.z);
        assert!(place(&studio, &own).distance(old[0] + flipped) < 2e-3);
    }

    fn on_flesh(studio: &Studio, camera: &OrbitCamera, bone: &str) -> [f32; 2] {
        let bone = &studio.flesh.part(bone).unwrap().posed;
        camera.locate(0.5 * (bone.start() + bone.end()))
    }

    #[test]
    fn whole_limbs_are_picked_by_their_flesh() {
        let (mut studio, camera) = hand("limbs");
        let at = |studio: &Studio, bone| on_flesh(studio, &camera, bone);
        let [thumb, finger] =
            ["thumb.1", "finger.2"].map(|bone| studio.whole_limb_at(&camera, at(&studio, bone)));
        let [thumb, finger] = [thumb.unwrap(), finger.unwrap()];
        assert_eq!(thumb, Part::Limb("thumb.0".into()));
        assert_eq!(studio.toggle_part(finger.clone(), Some(thumb)), None);
        // In the order of the clicks.
        let names = ["thumb.0", "finger.0"].map(|name| studio.armature.find(name).unwrap());
        assert_eq!(studio.group_limbs(), names);

        // They go as one, by the flesh of either.
        let joints = ["thumb.1", "thumb.2", "finger.1", "finger.2"];
        let before = joints.map(|name| place(&studio, name));
        let from = at(&studio, "finger.2");
        assert!(studio.group_press(&camera, from, Some(0.001)));
        let by = Vec3::new(0.03, 0.04, 0.0);
        let to = camera.locate(before[3] + by);
        let tip = camera.locate(before[3]);
        let to = [0, 1].map(|i| from[i] + to[i] - tip[i]);
        studio.group_drag(&camera, to, Follow::Limb);
        assert_eq!(studio.group_release(), None);
        for (name, old) in joints.iter().zip(before) {
            assert!(place(&studio, name).distance(old + by) < 5e-3, "{name}");
        }
        assert!(studio.delete_group());
        assert!(studio.handle_named("thumb.1").is_none());
        assert!(studio.handle_named("finger.1").is_none());
        assert!(studio.handle_named("palm.1").is_some());
        // One step back for all of them, and one to take them off again.
        studio.undo();
        for (name, old) in joints.iter().zip(before) {
            assert!(place(&studio, name).distance(old + by) < 5e-3, "{name}");
        }
        studio.redo();
        assert!(studio.handle_named("thumb.1").is_none());
        assert!(studio.handle_named("finger.1").is_none());
        studio.undo();
        assert!(studio.handle_named("thumb.1").is_some());

        // A box around a finger takes all of it, and does without the marks.
        let corners = [Vec3::new(0.17, -0.1, 0.0), Vec3::new(0.7, 0.2, 0.0)];
        let corners = corners.map(|p| camera.locate(p));
        for with_joints in [true, false] {
            assert_eq!(
                studio.select_box(&camera, corners, with_joints),
                Some(finger.clone())
            );
        }
    }
}
