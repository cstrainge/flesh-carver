//! What is selected, and what is under the pointer.

use super::*;

impl App {
    pub(super) fn selected(&self) -> Option<usize> {
        let handle = self.studio.handle_named(self.selected.as_ref()?)?;
        match self.tool {
            Tool::Select | Tool::Stretch | Tool::Grow => Some(handle),
            Tool::Pose | Tool::Muscle => self.studio.folding(handle),
            Tool::Shape
            | Tool::Fan
            | Tool::Web
            | Tool::Fat
            | Tool::Skin
            | Tool::Plate
            | Tool::String
            | Tool::Scar
            | Tool::Cut
            | Tool::Sculpt
            | Tool::Vein
            | Tool::Mask
            | Tool::Hair
            | Tool::Fuse
            | Tool::Duplicate
            | Tool::Plug(_) => None,
        }
    }

    /// What the Select tool holds.
    pub(super) fn to_copy(&self) -> Option<String> {
        if self.tool != Tool::Select {
            return None;
        }
        let part = self.studio.selected_part().map(|part| part.to_string());
        part.or_else(|| Some(self.studio.handle_name(self.selected()?).to_owned()))
    }

    pub(super) fn copy_across(&mut self) {
        self.stop_playing();
        let Some(name) = self.to_copy() else {
            return;
        };
        match self.studio.copy_across(&name) {
            // The copy gave it another name.
            Some(name) if self.selected.is_some() => self.selected = Some(name),
            Some(_) => {}
            None => self.say("Something else in the creature's file keeps this from being copied."),
        }
    }

    /// A joint of the limb that was touched last.
    pub(super) fn limb(&self) -> Option<usize> {
        self.studio.handle_named(self.selected.as_ref()?)
    }

    /// The joint that a pin goes on: the one that was taken hold of, and not the one that
    /// bent, which is what the other settings are for.
    pub(super) fn pinnable(&self) -> Option<usize> {
        self.selected.as_ref()?;
        self.studio.handle_named(self.touched.as_ref()?)
    }

    /// The joint whose limits can be set.
    pub(super) fn turned(&self) -> Option<usize> {
        match self.tool {
            Tool::Pose => self.studio.turning_handle(self.limb()?),
            Tool::Select | Tool::Stretch => self.limb().filter(|joint| self.studio.turns(*joint)),
            _ => None,
        }
    }

    /// The dial for the limits of the joint in hand.
    pub(super) fn limits_on(&self, on_window: impl Fn([f32; 2]) -> [f32; 2]) -> Option<Limits> {
        if self.tool != Tool::Pose || self.playing.is_some() {
            return None;
        }
        let turned = self.turned()?;
        let dial = self.studio.turn_dial(turned, &self.camera)?;
        let hovered = self.limit.filter(|_| self.drag.is_none());
        let ghosts = hovered.map_or_else(Vec::new, |grip| {
            self.studio.ghosts(turned, &self.camera, grip)
        });
        let line = |line: Vec<[f32; 2]>| line.into_iter().map(&on_window).collect();
        let grips = dial.grips.into_iter();
        Some(Limits {
            middle: on_window(dial.middle),
            is_cone: dial.is_cone,
            edge: line(dial.edge),
            needle: on_window(dial.needle),
            ring: line(dial.ring),
            twist: line(dial.twist),
            bends: dial
                .bends
                .into_iter()
                .map(|(grip, way)| (grip, line(way)))
                .collect(),
            stuck: dial.stuck.into_iter().map(&on_window).collect(),
            grips: grips.map(|(grip, at)| (grip, on_window(at))).collect(),
            hot: self.limit,
            ghosts: ghosts
                .into_iter()
                .map(|bone| bone.map(&on_window))
                .collect(),
        })
    }

    /// How far the limb in hand glides, on the skin.
    pub(super) fn glide_rim(&self) -> Vec<Vec3> {
        let turned = self
            .turned()
            .filter(|_| self.tool == Tool::Pose && self.playing.is_none());
        turned.map_or_else(Vec::new, |joint| self.studio.glide_rim(joint))
    }

    pub(super) fn limit_under_cursor(&self) -> Option<TurnGrip> {
        if self.tool != Tool::Pose {
            return None;
        }
        let (at, reach) = self.touch()?;
        self.studio
            .turn_grip_near(self.turned()?, &self.camera, at, reach)
    }

    pub(super) fn loose_dial(&self, limb: usize) -> Dial {
        Dial {
            label: FLOPPY.to_owned(),
            value: self.studio.loose(limb),
            range: [0.0, 1.0],
        }
    }

    pub(super) fn loosen(&mut self, loose: f32) {
        self.stop_playing();
        if let Some(limb) = self.limb()
            && !self.studio.set_loose(limb, loose)
        {
            self.say("Something else in the creature's file sets how loose this is.");
        }
        self.tuning = Some(Tuning::Joint);
    }

    /// What the dials are for.
    pub(super) fn tunes(&self) -> Tunes {
        match self.tool {
            Tool::Select if self.studio.tunes_row() => Tunes::Row,
            Tool::Select
                if let Some(joint) = &self.selected
                    && self.studio.tunes_split(joint) =>
            {
                Tunes::Split
            }
            Tool::Select if self.studio.picked().is_some() => Tunes::Plate,
            Tool::Select if self.studio.has_picked_strap() => Tunes::Strap,
            Tool::Select
                if self.tuned == Some(Tunes::Web) && self.studio.picked_web_name().is_none() =>
            {
                Tunes::Nothing
            }
            Tool::Select if let Some(tuned) = self.tuned => tuned,
            _ if self.sets_thickness() && self.selected.is_some() => Tunes::Limb,
            Tool::Plate => Tunes::Plate,
            Tool::String => Tunes::String,
            Tool::Pose => Tunes::Loose,
            Tool::Shape => Tunes::Shape,
            Tool::Hair => Tunes::Lock,
            Tool::Web
                if self.tuned == Some(Tunes::Web) && self.studio.picked_web_name().is_some() =>
            {
                Tunes::Web
            }
            Tool::Muscle => Tunes::Strap,
            Tool::Skin => Tunes::Skin,
            Tool::Fan => match self.studio.feature() {
                Some(Feature::Eye) => Tunes::Eye,
                Some(Feature::Mouth) => Tunes::Mouth,
                None => Tunes::Fan,
            },
            _ => Tunes::Nothing,
        }
    }

    /// Whether the brush for masks is in hand.
    pub(super) fn paints(&self) -> bool {
        self.tool == Tool::Mask || self.tool == Tool::Skin && self.studio.is_hide_painted()
    }

    /// Whether the tool in hand sets how thick the selected joint is, and not its tone.
    pub(super) fn sets_thickness(&self) -> bool {
        matches!(self.tool, Tool::Select | Tool::Stretch | Tool::Grow)
    }

    pub(super) fn select(&mut self, handle: Option<usize>) {
        self.tuned = None;
        self.is_whole = false;
        self.selected = handle.map(|handle| self.studio.handle_name(handle).to_owned());
    }

    /// A point of the window, in window heights right and up from its middle.
    pub(super) fn place(&self, at: Point) -> [f32; 2] {
        let [width, height] = self.sheet.size.map(f64::from);
        let x = (at.x - 0.5 * width) / height;
        let y = (0.5 * height - at.y) / height;
        [x as f32, y as f32]
    }

    /// The ray under a point of the window.
    pub(super) fn ray(&self, at: Point) -> Vec3 {
        let [x, y] = self.place(Point::new(at.x + self.aside[0], at.y + self.aside[1]));
        self.camera.ray(x, y)
    }

    /// Whether the cursor is over a panel.
    pub(super) fn is_over_panel(&self) -> bool {
        self.is_opening()
            || self.choices.is_some()
            || self.next.is_some()
            || !self.crashed.is_empty()
            || self.is_covered
    }

    /// Whether a drag from here turns or slides the view, whatever is under it.
    pub(super) fn is_steering(&self) -> bool {
        self.modifiers.shift_key() || self.modifiers.alt_key()
    }

    /// Where the cursor is and how far around it counts, in window heights.
    pub(super) fn touch(&self) -> Option<([f32; 2], f32)> {
        Some((self.place(self.cursor), self.reach()))
    }

    /// How far around a mark still counts as on it, in window heights.
    pub(super) fn reach(&self) -> f32 {
        let height = self.sheet.size[1] as f32;
        HANDLE_REACH * (height / 900.0).max(1.0) / height
    }

    /// The joint whose marker is under the cursor.
    pub(super) fn marker_under_cursor(&self) -> Option<usize> {
        let is_there = self.show_bones || self.finds_hidden_bones();
        let (at, reach) = self.touch().filter(|_| is_there)?;
        let selected = self.selected().filter(|_| self.tool == Tool::Select);
        if self.show_bones {
            self.studio
                .handle_near_on(selected, &self.camera, at, reach)
        } else {
            self.studio
                .handle_in_sight_near(selected, &self.camera, at, reach)
        }
    }

    /// The handle of what is selected that is here, and whose it is. Both what lights up and
    /// what a press takes hold of come from this.
    pub(super) fn gizmo_under(&self, at: [f32; 2], reach: f32) -> Option<(GizmoOf, Grip)> {
        let camera = &self.camera;
        let plate = self.studio.grip_near(camera, at, reach);
        if let Some(grip) = plate {
            return Some((GizmoOf::Plate, grip));
        }
        if let Some(limb) = self.limb_in_hand() {
            let grip = self.studio.limb_grip_near(limb, camera, at, reach);
            grip.map(|grip| (GizmoOf::Limb(limb), grip))
        } else {
            self.selected().and_then(|joint| {
                let grip = self.studio.joint_grip_near(joint, camera, at, reach);
                grip.map(|grip| (GizmoOf::Joint(joint), grip))
            })
        }
    }

    /// Whether bones that are hidden still light up under the pointer, and can be grabbed.
    /// Other tools work on the flesh, where a joint that nobody sees would be in the way.
    pub(super) fn finds_hidden_bones(&self) -> bool {
        matches!(self.tool, Tool::Select | Tool::Pose | Tool::Stretch)
    }

    /// The bone to light up: the one that ends at the joint under the pointer, or else the
    /// one that the pointer is on.
    pub(super) fn bone_under_cursor(&self) -> Option<flesh_kernel::BoneLine> {
        if !self.finds_hidden_bones() || self.grip.is_some() || self.limit.is_some() {
            return None;
        }
        if let Some(bone) = self.hovered.and_then(|handle| self.studio.bone_to(handle)) {
            return Some(bone);
        }
        let (at, reach) = self.touch()?;
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        // A click there would pick up something else.
        let is_covered =
            self.plate_under_cursor().is_some() || self.studio.strap_under(eye, ray).is_some();
        if is_covered && self.tool == Tool::Select {
            return None;
        }
        self.studio
            .bone_near(&self.camera, at, reach)
            .or_else(|| (!is_covered).then(|| self.studio.bone_ends_under(eye, ray))?)
    }

    /// The segment of a divided bone that a drag here would make longer or shorter.
    pub(super) fn segment_under_cursor(&self) -> Option<Arc<str>> {
        // Without its key, Grow moves what is there too.
        let moves = self.tool == Tool::Stretch || self.tool == Tool::Grow && !self.makes();
        if !moves || self.marker_under_cursor().is_some() {
            return None;
        }
        self.studio
            .segment_under(self.camera.eye(), self.ray(self.cursor))
    }

    /// The joint that the tool would take hold of here. Any flesh will do.
    pub(super) fn joint_under_cursor(&self) -> Option<usize> {
        // A segment of a bone is what it looks like, and not a joint next to it.
        if self.segment_under_cursor().is_some() {
            return None;
        }
        match self.tool {
            Tool::Shape
            | Tool::Fan
            | Tool::Web
            | Tool::Fat
            | Tool::Skin
            | Tool::Scar
            | Tool::Sculpt
            | Tool::Vein
            | Tool::Mask
            | Tool::Hair
            | Tool::Plate
            | Tool::Fuse
            | Tool::Duplicate
            | Tool::Plug(_) => None,
            // New limbs come out of the flesh itself, and muscles go on it.
            Tool::Grow | Tool::Muscle => self.marker_under_cursor(),
            // What is solid has no flesh to pull at, so any place on it will do.
            Tool::Select => self.marker_under_cursor().or_else(|| {
                let ray = self.ray(self.cursor);
                self.studio.solid_under(self.camera.eye(), ray)
            }),
            Tool::Pose if self.studio.shaped().is_some() && self.studio.pulls_skin() => None,
            Tool::Pose | Tool::Stretch | Tool::String | Tool::Cut => {
                self.marker_under_cursor().or_else(|| {
                    let ray = self.ray(self.cursor);
                    if self.tool == Tool::Pose
                        && (self.studio.is_on_tug(&self.camera, ray)
                            || self.studio.face_under(&self.camera, ray).is_some())
                    {
                        return None;
                    }
                    let eye = self.camera.eye();
                    let swing = (self.tool == Tool::Pose)
                        .then(|| self.studio.handle_to_swing(eye, ray))
                        .flatten();
                    let is_cutting = self.tool == Tool::Cut;
                    swing.or_else(|| match self.tool {
                        Tool::Pose => self.studio.handle_to_pull(eye, ray),
                        _ => self.studio.handle_under(eye, ray, is_cutting),
                    })
                })
            }
        }
    }

    /// The string that a cut here would take off. A joint's marker comes first.
    pub(super) fn string_under_cursor(&self) -> Option<HungString> {
        if self.tool != Tool::Cut || self.marker_under_cursor().is_some() {
            return None;
        }
        let (at, reach) = self.touch()?;
        self.studio.string_near(&self.camera, at, 0.6 * reach)
    }

    /// The scar that a cut here would wipe off. A joint's marker comes first.
    pub(super) fn lock_under_cursor(&self) -> Option<([usize; 2], f32)> {
        if self.tool != Tool::Cut || self.marker_under_cursor().is_some() {
            return None;
        }
        let (at, reach) = self.touch()?;
        self.studio.lock_near(&self.camera, at, reach)
    }

    pub(super) fn scar_under_cursor(&self) -> Option<Vec<Vec3>> {
        if self.tool != Tool::Cut || self.marker_under_cursor().is_some() {
            return None;
        }
        let ray = self.ray(self.cursor);
        let scar = self.studio.scar_at(self.camera.eye(), ray);
        (!scar.is_empty()).then_some(scar)
    }

    /// The plate that a cut here would take out. A scar in it comes first.
    pub(super) fn plate_under_cursor(&self) -> Option<Arc<str>> {
        let at = self.place(self.cursor);
        self.studio.plate_near(&self.camera, at)
    }

    /// The strung muscle that a cut here would take off. A scar on it comes first.
    pub(super) fn strap_under_cursor(&self) -> Option<Arc<str>> {
        if self.tool != Tool::Cut || self.marker_under_cursor().is_some() {
            return None;
        }
        self.studio
            .strap_under(self.camera.eye(), self.ray(self.cursor))
    }

    /// The skin between limbs that is under the cursor. A joint's marker comes first.
    pub(super) fn web_under_cursor(&self) -> Option<Arc<str>> {
        if self.marker_under_cursor().is_some() {
            return None;
        }
        self.studio
            .web_under(self.camera.eye(), self.ray(self.cursor))
    }

    /// Whether the pointer is on a dot, and nothing is in hand.
    pub(super) fn is_pointing_at(&self, dot: Vec3) -> bool {
        self.drag.is_none()
            && self
                .touch()
                .is_some_and(|(at, reach)| self.studio.is_near_dot(&[dot], &self.camera, at, reach))
    }

    /// The joint that was selected, where [`selected`](Self::selected) goes for the one that
    /// folds before it.
    pub(super) fn muscled_end(&self) -> Option<usize> {
        self.studio.handle_named(self.selected.as_ref()?)
    }

    /// The bones whose own muscle can slide along them with the tool in hand, by their ends,
    /// and where it is thickest: the one that is selected and the one under the pointer.
    pub(super) fn limb_bulges(&self) -> Vec<(usize, Vec3)> {
        let is_on = self.tool == Tool::Muscle && !self.makes() && self.playing.is_none();
        if !(is_on || self.studio.is_sliding_bulge()) || !self.studio.muscles().is_empty() {
            return Vec::new();
        }
        let selected = self.muscled_end();
        let hint = self.bulge_hint.filter(|hint| selected != Some(*hint));
        let ends = selected.into_iter().chain(hint);
        ends.filter_map(|end| Some((end, self.studio.bulge_place(end)?)))
            .collect()
    }

    /// The one of them whose dot is here.
    pub(super) fn limb_bulge_near(&self, at: [f32; 2], reach: f32) -> Option<usize> {
        let bulges = self.limb_bulges().into_iter();
        let near = bulges.filter_map(|(end, place)| {
            let [x, y] = self.camera.locate(place);
            let away = (x - at[0]).hypot(y - at[1]);
            (away < reach).then_some((end, away))
        });
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(end, _)| end)
    }

    pub(super) fn find_bulge_hint(&mut self) {
        let ray = self.ray(self.cursor);
        self.bulge_hint = self.studio.limb_muscle_under(self.camera.eye(), ray);
    }

    /// What of the selected muscles a press here takes hold of, or lights up before it.
    pub(super) fn muscle_hold(&self, at: [f32; 2], reach: f32) -> Option<MuscleHold> {
        let makes = self.tool == Tool::Muscle && self.makes();
        self.studio.muscle_hold(&self.camera, at, reach, makes)
    }

    pub(super) fn take_muscle(
        &mut self,
        hold: MuscleHold,
        at: [f32; 2],
        reach: f32,
    ) -> Option<Drag> {
        self.muscles_before = self.studio.muscles().to_vec();
        self.select(None);
        let (is_held, drag) = match hold {
            MuscleHold::Knot(kind) => {
                self.held_knot = Some(kind);
                let is_held = self.studio.knot_press(kind, &self.camera, at, reach);
                (is_held, Drag::Strap)
            }
            MuscleHold::Grip(grip) => {
                self.grip = Some(grip);
                let is_held = self.studio.muscle_grip_press(&self.camera, at, grip);
                (is_held, Drag::Muscles)
            }
        };
        Some(if is_held { drag } else { Drag::Done })
    }

    /// The place where two limbs meet that a click here would melt or part.
    pub(super) fn meeting_under_cursor(&self) -> Option<Meeting> {
        if self.tool != Tool::Fuse {
            return None;
        }
        let (at, reach) = self.touch()?;
        self.studio.meeting_near(&self.camera, at, reach)
    }

    /// The limbs that a click here is about: the one to take as done, or with Shift the one
    /// that is to be made like it, and with the mirror on the one across from that.
    pub(super) fn limb_to_duplicate(&self) -> Vec<JointId> {
        let is_elsewhere = self.is_over_panel() || self.aim.is_some() || self.drag.is_some();
        if self.tool != Tool::Duplicate || is_elsewhere || self.modifiers.alt_key() {
            return Vec::new();
        }
        let under = self
            .studio
            .limb_under(&self.camera, self.place(self.cursor));
        match under {
            Some(limb) if self.modifiers.shift_key() => self.studio.to_make_like_it(limb),
            limb => limb.into_iter().collect(),
        }
    }

    /// Makes limbs like the one that is done.
    pub(super) fn duplicate(&mut self, onto: &[JointId]) {
        self.stop_playing();
        match self.studio.duplicate_more(onto) {
            Some(1) => self.say("Done. Undo takes it back."),
            Some(count) => self.say(format!("Done on {count} limbs. Undo takes it back.")),
            None => self.say("These two can't be made alike."),
        }
        self.changed = true;
    }
}
