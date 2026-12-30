//! What a press of the button takes hold of.

use super::*;

/// Why a brush does nothing where it was pressed.
pub(super) const TOO_HARD: &str = "Plates are too hard to fold, and eyes and teeth take no clay.";

impl App {
    /// Uses the tool on what is under the cursor. Returns `None` if there is nothing.
    pub(super) fn press(&mut self) -> Option<Drag> {
        // The view can still be turned.
        if self.waits_for_plugin(None) {
            return None;
        }
        if self.playing.is_some() && self.animate.is_on {
            // It can be turned around while it goes on.
            return None;
        }
        // What swings on its own is hard to work on.
        self.pause();
        if self.swung.take().is_some() || self.studio.shows_take() {
            self.studio.steady();
            self.changed = true;
        }
        if self.tool != Tool::Pose {
            self.wobbled = None;
            self.changed |= self.studio.lay_flat();
        }
        if let Some(drag) = self.press_split() {
            return Some(drag);
        }
        if let Some(drag) = self.press_bend() {
            return Some(drag);
        }
        self.was_making = false;
        let picks = self.tool == Tool::Select || self.tool == Tool::Plate && !self.makes();
        if picks && self.double_click() {
            return Some(Drag::Done);
        }
        // Picking and posing have nothing to do with layers.
        if !matches!(self.tool, Tool::Select | Tool::Pose)
            && let Some(why) = self.studio.why_not_on_layer()
            && self.is_on_skin()
        {
            self.say(format!(
                "{why}. Pick another edit layer, or the plain creature."
            ));
            return Some(Drag::Done);
        }
        if self.plug_in_hand().is_some() {
            return self.press_plug().then_some(Drag::Plug);
        }
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        match self.tool {
            Tool::Select => {
                let (at, reach) = self.touch()?;
                self.grabbed_at = self.cursor;
                if self.modifiers.control_key() || self.modifiers.super_key() {
                    return Some(Drag::Box);
                }
                if self.studio.pulls_row() && self.is_on_skin() {
                    let limb = self.selected();
                    let is_on_limb = limb.is_some() && self.joint_under_cursor() == limb;
                    if self.studio.row_press(limb, is_on_limb, &self.camera, at) {
                        self.select(None);
                        return Some(Drag::Row);
                    }
                }
                if !self.studio.group().is_empty() {
                    let marked = Some(reach);
                    if self.studio.group_grip_press(&self.camera, at, reach) {
                        self.grip = self.studio.group_grip_in_hand();
                        return Some(Drag::Group);
                    }
                    if self.studio.group_press(&self.camera, at, marked) {
                        return Some(Drag::Group);
                    }
                    // Turning the view keeps them.
                    let is_on_part = self.studio.part_at(&self.camera, at, marked).is_some()
                        || self.joint_under_cursor().is_some()
                        || self.is_on_loose_part();
                    if !is_on_part {
                        return None;
                    }
                    self.studio.ungroup();
                }
                // What is lit is what gets grabbed, whatever part is behind it. So this goes in
                // the same order as `hover`.
                if let Some(hold) = self.muscle_hold(at, reach) {
                    return self.take_muscle(hold, at, reach);
                }
                // All arms look alike this way, and none takes hold of something in its guard.
                #[expect(clippy::collapsible_match)]
                match self.gizmo_under(at, reach).map(|(of, _)| of) {
                    Some(GizmoOf::Plate) => {
                        if self.studio.select_press(&self.camera, at, reach) {
                            self.grip = self.studio.grip_in_hand();
                            self.select(None);
                            return Some(Drag::Part);
                        }
                    }
                    Some(GizmoOf::Limb(limb)) => {
                        if self.studio.limb_grip_press(limb, &self.camera, at, reach) {
                            self.grip = self.studio.limb_grip_in_hand();
                            return Some(Drag::Part);
                        }
                    }
                    Some(GizmoOf::Joint(joint)) => {
                        if self.studio.joint_grip_press(joint, &self.camera, at, reach) {
                            self.grip = self.studio.joint_grip_in_hand();
                            return Some(Drag::Part);
                        }
                    }
                    None => {}
                }
                if self.studio.eye_under(eye, ray).is_some()
                    && self.studio.eye_press(&self.camera, ray)
                {
                    self.studio.deselect();
                    self.select(None);
                    self.tuned = Some(Tunes::Eye);
                    return Some(Drag::Eye);
                }
                if self.studio.select_press(&self.camera, at, reach) {
                    self.grip = self.studio.grip_in_hand();
                    self.select(None);
                    return Some(Drag::Part);
                }
                let handle = self.joint_under_cursor();
                if let Some(handle) = handle {
                    self.studio.deselect();
                    // A claw or a horn goes as one piece, wherever the artist takes hold of it.
                    if self.studio.is_tucked(handle)
                        && let Some(first) = self.studio.solid_limb(handle)
                        && self.studio.solid_move_press(first, &self.camera, at)
                    {
                        self.select(Some(handle));
                        self.is_whole = true;
                        return Some(Drag::Part);
                    }
                    if self.studio.limb_press(handle, &self.camera, at) {
                        self.select(Some(handle));
                        return Some(Drag::Part);
                    }
                    self.studio.grab(handle, &self.camera, ray, Tool::Stretch);
                    self.select(Some(handle));
                    self.hovered = Some(handle);
                    return Some(Drag::Joint);
                }
                self.studio.deselect_plate();
                if self.studio.muscles_press(&self.camera, at) {
                    self.select(None);
                    return Some(Drag::Muscles);
                }
                if self.studio.web_press(&self.camera, ray) {
                    return Some(Drag::Web);
                }
                // One that is picked goes along by its flesh, like any other part.
                if let Some(joint) = self.held_joint_under_cursor() {
                    if self.studio.limb_press(joint, &self.camera, at) {
                        return Some(Drag::Part);
                    }
                    self.studio.grab(joint, &self.camera, ray, Tool::Stretch);
                    self.hovered = Some(joint);
                    return Some(Drag::Joint);
                }
                let limb = self.held_limb_under_cursor()?;
                self.studio
                    .limb_flesh_press(limb, &self.camera, at)
                    .then_some(Drag::Part)
            }
            Tool::Pose | Tool::Stretch | Tool::Grow => {
                if let Some(limit) = self.limit_under_cursor()
                    && let (Some(joint), Some((at, reach))) = (self.turned(), self.touch())
                    && self.studio.turn_press(joint, &self.camera, at, reach)
                {
                    self.limit = Some(limit);
                    self.grabbed_at = self.cursor;
                    return Some(Drag::Limit);
                }
                if self.segment_under_cursor().is_some()
                    && let Some((at, _)) = self.touch()
                    && self.studio.segment_press(&self.camera, ray, at)
                {
                    self.grabbed_at = self.cursor;
                    return Some(Drag::Part);
                }
                self.was_making = self.tool == Tool::Grow && self.makes();
                // Without the key, Grow moves what is there, like Stretch.
                let tool = match self.tool {
                    Tool::Grow if !self.was_making => Tool::Stretch,
                    tool => tool,
                };
                let handle = self.joint_under_cursor();
                if handle.is_none()
                    && self.tool == Tool::Pose
                    && self.studio.tug_press(&self.camera, ray)
                {
                    self.select(None);
                    self.grabbed_at = self.cursor;
                    return Some(Drag::Tug);
                }
                if let Some(handle) = handle {
                    if self.tool == Tool::Pose && self.studio.is_stuck(handle) {
                        self.say("Everything from here to the middle of the body is locked.");
                    }
                    // Its root moves all of it and its tip makes it longer or points it, so that
                    // neither can leave the other behind.
                    if tool == Tool::Stretch
                        && self.studio.is_tucked(handle)
                        && let (Some(first), Some((at, _))) =
                            (self.studio.solid_limb(handle), self.touch())
                        && self
                            .studio
                            .solid_stretch_press(first, handle, &self.camera, at)
                    {
                        self.select(Some(handle));
                        self.touched.clone_from(&self.selected);
                        self.grabbed_at = self.cursor;
                        return Some(Drag::Part);
                    }
                    let swings = self.tool == Tool::Pose
                        && self.marker_under_cursor().is_none()
                        && self.studio.grab_to_swing(&self.camera, ray);
                    if !swings {
                        self.studio.grab(handle, &self.camera, ray, tool);
                    }
                } else if self.tool == Tool::Pose && self.studio.face_press(&self.camera, ray) {
                    self.select(None);
                    self.grabbed_at = self.cursor;
                    return Some(Drag::Face);
                } else if self.tool == Tool::Grow && !self.was_making {
                    return self.is_on_skin().then_some(Drag::Bare);
                } else if !self.was_making || !self.studio.grab_flesh(&self.camera, ray) {
                    return None;
                }
                // The end of a solid part is what gets pulled, and where it starts is what bends.
                let stiff = handle.filter(|_| self.tool == Tool::Pose);
                let bends = stiff.and_then(|handle| self.studio.bend_of_solid(handle));
                self.select(handle);
                self.touched.clone_from(&self.selected);
                if bends.is_some() {
                    self.select(bends);
                }
                self.hovered = handle;
                self.grabbed_at = self.cursor;
                Some(Drag::Joint)
            }
            Tool::Muscle if self.makes() => {
                self.was_making = true;
                self.grabbed_at = self.cursor;
                if let Some((at, reach)) = self.touch()
                    && let Some(hold) = self.muscle_hold(at, reach)
                {
                    return self.take_muscle(hold, at, reach);
                }
                if !self.is_on_skin() {
                    return Some(Drag::Box);
                }
                if self.studio.lay_press(&self.camera, self.place(self.cursor)) {
                    return Some(Drag::Muscles);
                }
                if self.studio.press_muscle(&self.camera, ray) {
                    self.select(self.studio.muscle_end());
                    return Some(Drag::Muscle);
                }
                self.say(
                    "Swell only works on limbs with straight bones, like the ones you pull out \
                     with Grow. Try Single.",
                );
                Some(Drag::Done)
            }
            Tool::Muscle => {
                self.was_making = false;
                self.grabbed_at = self.cursor;
                let (at, reach) = self.touch()?;
                self.muscles_before = self.studio.muscles().to_vec();
                let mut hold = self.muscle_hold(at, reach);
                if hold.is_none()
                    && let Some(name) = self.studio.hinted_muscle(&self.camera, at, reach)
                    && self.studio.pick_by_dot(&name, &self.camera, at, reach)
                {
                    hold = self.muscle_hold(at, reach);
                }
                if let Some(hold) = hold {
                    return self.take_muscle(hold, at, reach);
                }
                self.find_bulge_hint();
                if let Some(end) = self.limb_bulge_near(at, reach)
                    && self.studio.bulge_press(end, &self.camera, at)
                {
                    self.select(Some(end));
                    return Some(Drag::Muscle);
                }
                if self.studio.muscles_press(&self.camera, at) {
                    self.select(None);
                    return Some(Drag::Muscles);
                }
                // A miss beside a selected muscle must not swell the limb.
                if !self.studio.muscles().is_empty() {
                    return self.is_on_skin().then_some(Drag::Bare);
                }
                if self.studio.has_muscle_under(eye, ray)
                    && self.studio.press_muscle(&self.camera, ray)
                {
                    self.select(self.studio.muscle_end());
                    return Some(Drag::Muscle);
                }
                self.is_on_skin().then_some(Drag::Bare)
            }
            Tool::Shape => {
                self.studio.seen().raycast(eye, ray)?;
                let chosen = self.selected.as_ref();
                let chosen = chosen.and_then(|joint| self.studio.handle_named(joint));
                if self.studio.press_shape(&self.camera, ray, chosen) {
                    return Some(Drag::Shape);
                }
                if self.studio.shapes_spot() {
                    self.say("The skin here can't be pulled like this. Try All around, or Sculpt.");
                }
                Some(Drag::Done)
            }
            Tool::Fan if self.studio.feature() == Some(Feature::Mouth) => {
                // Beside the creature it turns the view.
                self.studio.seen().raycast(eye, ray)?;
                if !self.makes() && self.studio.mouth_under(eye, ray) != Some(true) {
                    return Some(Drag::Bare);
                }
                self.grabbed_at = self.cursor;
                if !self.studio.jaw_press(&self.camera, ray) {
                    self.say("A mouth goes on the end of a limb that is thick enough for one.");
                    return Some(Drag::Done);
                }
                Some(Drag::Jaw)
            }
            Tool::Fan if self.studio.feature() == Some(Feature::Eye) => {
                self.grabbed_at = self.cursor;
                if !self.makes() && self.studio.eye_under(eye, ray).is_none() {
                    return self.is_on_skin().then_some(Drag::Bare);
                }
                let has_hold = self.studio.eye_press(&self.camera, ray);
                has_hold.then_some(Drag::Eye)
            }
            Tool::Fan if !self.makes() => {
                let (at, _) = self.touch()?;
                self.grabbed_at = self.cursor;
                if let Some(nose) = self.studio.nose_under(eye, ray) {
                    self.studio.grab(nose, &self.camera, ray, Tool::Stretch);
                    return Some(Drag::Joint);
                }
                if self.studio.fan_press(&self.camera, at) {
                    return Some(Drag::Fan);
                }
                self.is_on_skin().then_some(Drag::Bare)
            }
            Tool::Fan if self.studio.lacks_file() => {
                self.studio.seen().raycast(eye, ray)?;
                self.say("This arm is only a sample. Start a new creature for that piece.");
                Some(Drag::Done)
            }
            Tool::Fan => {
                let (at, _) = self.touch()?;
                self.grabbed_at = self.cursor;
                self.studio.fan_pull(&self.camera, at).then_some(Drag::Fan)
            }
            Tool::Web => {
                let (at, reach) = self.touch()?;
                self.grabbed_at = self.cursor;
                if self.makes() {
                    return self
                        .studio
                        .line_press(&self.camera, at)
                        .then_some(Drag::Line);
                }
                if self.studio.line_grab(&self.camera, at, reach) {
                    return Some(Drag::Line);
                }
                if self.studio.web_press(&self.camera, ray) {
                    return Some(Drag::Web);
                }
                self.is_on_skin().then_some(Drag::Bare)
            }
            Tool::Skin if self.paints() => {
                let wipes = self.digs();
                if self.studio.hide_press(&self.camera, ray, wipes) {
                    return Some(Drag::Sculpt);
                }
                self.studio.seen().raycast(eye, ray)?;
                self.say(match self.studio.is_mask_locked() {
                    true => LOCKED,
                    false => "Plates, eyes and teeth wear no scales.",
                });
                Some(Drag::Done)
            }
            Tool::Skin => {
                self.studio.seen().raycast(eye, ray)?;
                self.studio.dress_press(eye, ray);
                self.changed = true;
                Some(Drag::Done)
            }
            Tool::Fat if self.studio.stuffs() => {
                self.stop_playing();
                self.changed = true;
                self.studio
                    .sac_press(&self.camera, ray)
                    .then_some(Drag::Sac)
            }
            // Nothing to take hold of there.
            Tool::Plug(_) => None,
            Tool::Fat => self
                .studio
                .press_fat(&self.camera, ray)
                .then_some(Drag::Fat),
            Tool::Plate => {
                let at = self.place(self.cursor);
                if self.makes() {
                    let has_hold = self.studio.plate_draw(&self.camera, at);
                    self.changed |= has_hold;
                    return has_hold.then_some(Drag::Plate);
                }
                let reach = self.reach();
                if self.studio.corner_press(&self.camera, at, reach) {
                    self.grip = self.studio.grip_in_hand();
                    return Some(Drag::Part);
                }
                self.changed = true;
                if self.studio.plate_press(&self.camera, at) {
                    return Some(Drag::Plate);
                }
                self.is_on_skin().then_some(Drag::Bare)
            }
            Tool::String => {
                let (at, reach) = self.touch()?;
                let has_hold = match self.makes() {
                    true => self.studio.string_pull(&self.camera, at, reach),
                    false => self.studio.string_press(&self.camera, at, reach),
                };
                has_hold.then_some(Drag::String)
            }
            Tool::Scar => {
                let is_fresh = self.digs();
                if self.studio.wound_press(&self.camera, ray, is_fresh) {
                    return Some(Drag::Sculpt);
                }
                // A plate, which takes gouges.
                self.studio.press(eye, ray).then_some(Drag::Paint)
            }
            Tool::Vein if self.has_command() => self
                .studio
                .vein_press(&self.camera, ray)
                .then_some(Drag::Sculpt),
            Tool::Sculpt | Tool::Vein if self.picks_strokes => {
                self.changed = true;
                self.grabbed_at = self.cursor;
                // The one in hand can be dragged from where another one is closer.
                self.is_repeat = self.studio.stroke_press(&self.camera, ray);
                if !self.is_repeat {
                    let has_hold = self.studio.pick_stroke(&self.camera, ray);
                    if !has_hold && self.tool == Tool::Vein {
                        self.studio.flesh().raycast(eye, ray)?;
                        return Some(Drag::VeinLimb);
                    }
                    if !has_hold {
                        return None;
                    }
                    self.studio.stroke_press(&self.camera, ray);
                }
                Some(Drag::Stroke)
            }
            Tool::Sculpt if self.trims() => {
                self.grabbed_at = self.cursor;
                Some(Drag::Trim)
            }
            Tool::Sculpt => {
                let [smooths, digs] = [self.modifiers.shift_key(), self.digs()];
                self.pressed = self.firmness();
                self.studio.set_press(self.pressed);
                if self.studio.sculpt_press(&self.camera, ray, smooths, digs) {
                    self.warn_of_lost_clay();
                    return Some(Drag::Sculpt);
                }
                // The flesh is there, so what is in the way is bone.
                self.studio.seen().raycast(eye, ray)?;
                self.say(TOO_HARD);
                Some(Drag::Done)
            }
            Tool::Vein => None,
            Tool::Mask => {
                let wipes = self.digs();
                if self.studio.mask_press(&self.camera, ray, wipes) {
                    return Some(Drag::Sculpt);
                }
                self.studio.seen().raycast(eye, ray)?;
                self.say(if self.studio.is_mask_inside() {
                    "This one is inside. Turn Cut open on in the Sculpt tool to dig down to it."
                } else if self.studio.is_mask_locked() {
                    LOCKED
                } else {
                    "Eyes and teeth take no paint."
                });
                Some(Drag::Done)
            }
            Tool::Hair => {
                let (at, reach) = self.touch()?;
                self.grabbed_at = self.cursor;
                if self.styles_hair() {
                    let is_down = self.studio.style_press(&self.camera, at);
                    return is_down.then_some(Drag::Lock);
                }
                if self.combs() {
                    let is_down = self.studio.comb_press(&self.camera, at);
                    return is_down.then_some(Drag::Lock);
                }
                if self.paints_hair() {
                    let takes_off = self.digs();
                    let is_down = self.studio.hair_press(&self.camera, at, takes_off);
                    return is_down.then_some(Drag::Lock);
                }
                if !self.makes() {
                    // One that sticks out past the body can be picked too.
                    let is_there = self.studio.lock_grab(&self.camera, at, reach)
                        || match self.studio.pulls_feathers() {
                            true => self.studio.feather_under(&self.camera, at, reach),
                            false => self.studio.lock_near(&self.camera, at, reach).is_some(),
                        };
                    if is_there {
                        return Some(Drag::Lock);
                    }
                    return self.is_on_skin().then_some(Drag::Bare);
                }
                if self.studio.lock_pull(&self.camera, at, reach) {
                    return Some(Drag::Lock);
                }
                self.studio.seen().raycast(eye, ray)?;
                self.say(match self.studio.pulls_feathers() {
                    true => "Feathers grow on the soft skin of a limb.",
                    false => "Hair does not grow on eyes and teeth.",
                });
                Some(Drag::Done)
            }
            Tool::Duplicate => {
                let Some(limb) = self.limb_to_duplicate().first().copied() else {
                    self.studio
                        .seen()
                        .raycast(eye, ray)
                        .filter(|_| !self.modifiers.alt_key())?;
                    self.say("This is the body itself. Click a limb that grows out of it.");
                    return Some(Drag::Done);
                };
                self.studio.set_finished(Some(limb));
                self.changed = true;
                Some(Drag::Done)
            }
            Tool::Fuse => {
                let meeting = self.meeting_under_cursor()?;
                if !self.studio.toggle_fuse(&meeting) {
                    self.say("These two are fused in another creature.");
                }
                self.changed = true;
                Some(Drag::Done)
            }
            Tool::Cut => {
                let target = self.part_to_cut()?;
                self.remove(target);
                Some(Drag::Done)
            }
        }
    }

    /// What a cut here would take off. What lies on top comes first.
    pub(super) fn part_to_cut(&self) -> Option<Target> {
        let kinds = [
            "string", "lock", "scar", "eye", "plate", "muscle", "web", "joint",
        ];
        kinds.iter().find_map(|kind| self.part_under_cursor(kind))
    }

    /// The part of this kind that is under the pointer.
    pub(super) fn part_under_cursor(&self, kind: &str) -> Option<Target> {
        match kind {
            "string" => (self.string_under_cursor()?.name).map(Target::String),
            "lock" => {
                let (lock, along) = self.lock_under_cursor()?;
                Some(Target::Lock(lock, along))
            }
            "scar" => self.scar_under_cursor().map(|_| Target::Scar),
            "eye" => {
                let ray = self.ray(self.cursor);
                (self.studio.eye_under(self.camera.eye(), ray)).map(Target::Eye)
            }
            // A joint's marker comes first.
            "plate" if self.marker_under_cursor().is_some() => None,
            "plate" => self.plate_under_cursor().map(Target::Plate),
            "muscle" => self.strap_under_cursor().map(Target::Strap),
            "web" => self.web_under_cursor().map(Target::Web),
            "joint" => self.joint_under_cursor().map(Target::Joint),
            _ => None,
        }
    }

    /// Takes something off the creature.
    pub(super) fn remove(&mut self, target: Target) {
        if let Some(why_not) = self.take_off(target) {
            self.say(why_not);
        }
    }

    /// The same, and says why if it has to stay.
    pub(super) fn take_off(&mut self, target: Target) -> Option<&'static str> {
        let (removed, why_not) = match target {
            Target::String(name) => (
                self.studio.string_delete(&name),
                "This string comes from another creature.",
            ),
            Target::Scar => {
                let ray = self.ray(self.cursor);
                (self.studio.erase(self.camera.eye(), ray), "")
            }
            Target::Lock(lock, along) => {
                self.studio.lock_cut(lock, along);
                (true, "")
            }
            Target::Sac => (
                self.studio.delete_sac(),
                "This comes from another creature.",
            ),
            Target::Tug => (
                self.studio.delete_tug(),
                "This comes from another creature.",
            ),
            Target::Eye(name) => (
                self.studio.eye_delete(&name),
                "This eye comes from another creature.",
            ),
            Target::Mouth => (
                self.studio.mouth_delete(),
                "This mouth comes from another creature.",
            ),
            Target::Plate(name) => (
                self.studio.plate_delete(&name),
                "This plate comes from another creature.",
            ),
            Target::Strap(name) => (
                self.studio.strap_delete(&name),
                "This muscle comes from another creature.",
            ),
            Target::Web(name) => (
                self.studio.web_delete(&name),
                "This skin comes from another creature.",
            ),
            Target::Joint(handle) => (
                self.studio.delete(handle),
                "This part has to stay. The body starts there, or it comes from another \
                 creature.",
            ),
            Target::Limb(first) => (
                self.studio.delete_from(first),
                "This limb comes from another creature.",
            ),
            Target::Corner(index) => (
                self.studio.remove_corner(index),
                "It needs at least this many corners.",
            ),
            Target::Hole(hole) => (self.studio.close_hole(hole), ""),
        };
        self.doomed.clear();
        self.hovered = None;
        self.changed = true;
        (!removed && !why_not.is_empty()).then_some(why_not)
    }

    /// What the Delete key takes off, whatever tool is in hand: what the pointer is on,
    /// or else what was picked last. Bare skin is no reason to lose a limb.
    pub(super) fn target_of_delete(&self) -> Option<Target> {
        if self.tool == Tool::Pose && self.studio.picked_tug().is_some() {
            return Some(Target::Tug);
        }
        if self.tool == Tool::Fat && self.studio.stuffs() && self.studio.picked_sac().is_some() {
            return Some(Target::Sac);
        }
        let shows_joints = self.tool.markers() != Markers::None;
        if !self.is_over_panel() {
            if let Some((at, reach)) = self.touch()
                && matches!(self.tool, Tool::Select | Tool::Plate)
                && let Some(Grip::Corner(index)) = self.studio.corner_near(&self.camera, at, reach)
            {
                return Some(Target::Corner(index));
            }
            if let Some((at, _)) = self.touch()
                && self.tool == Tool::Select
                && let Some(hole) = self.studio.hole_near(&self.camera, at)
            {
                return Some(Target::Hole(hole));
            }
            // What is picked goes, and not another part that the pointer happens to rest on.
            if self.tool == Tool::Select
                && let Some(picked) = self.picked_target()
            {
                return Some(picked);
            }
            if shows_joints && let Some(handle) = self.marker_under_cursor() {
                return Some(Target::Joint(handle));
            }
            if matches!(self.tool, Tool::String | Tool::Cut)
                && let Some((at, reach)) = self.touch()
                && let Some(string) = self.studio.string_near(&self.camera, at, 0.6 * reach)
                && let Some(name) = string.name
            {
                return Some(Target::String(name));
            }
            // All of it, where Cut only takes the end.
            if let Some((at, reach)) = self.touch()
                && let Some((lock, _)) = self.studio.lock_near(&self.camera, at, reach)
            {
                return Some(Target::Lock(lock, 0.0));
            }
            let ray = self.ray(self.cursor);
            if !self.studio.scar_at(self.camera.eye(), ray).is_empty() {
                return Some(Target::Scar);
            }
            if let Some(eye) = self.studio.eye_under(self.camera.eye(), ray) {
                return Some(Target::Eye(eye));
            }
            if let Some(plate) = self.plate_under_cursor() {
                return Some(Target::Plate(plate));
            }
            if let Some(strap) = self.studio.strap_under(self.camera.eye(), ray) {
                return Some(Target::Strap(strap));
            }
            if let Some(limb) = self.limb_in_hand().filter(|_| self.is_whole)
                && let Some(handle) = self.studio.handle_under(self.camera.eye(), ray, false)
                && self.studio.whole_limb(handle) == Some(limb)
            {
                return Some(Target::Limb(limb));
            }
            if let Some(web) = self.web_under_cursor() {
                return Some(Target::Web(web));
            }
        }
        self.picked_target()
    }

    /// What is picked, for Delete.
    fn picked_target(&self) -> Option<Target> {
        if let Some(limb) = self.limb_in_hand().filter(|_| self.is_whole) {
            return Some(Target::Limb(limb));
        }
        match self.tool {
            Tool::Plate | Tool::String => self.studio.picked().cloned().map(Target::Plate),
            Tool::Select if self.studio.picked().is_some() => {
                self.studio.picked().cloned().map(Target::Plate)
            }
            Tool::Select | Tool::Muscle if let Some(strap) = self.studio.picked_strap_name() => {
                Some(Target::Strap(strap))
            }
            Tool::Select if self.tuned == Some(Tunes::Mouth) => Some(Target::Mouth),
            Tool::Select | Tool::Web if self.tuned == Some(Tunes::Web) => {
                self.studio.picked_web_name().map(Target::Web)
            }
            Tool::Select if self.tuned == Some(Tunes::Eye) => {
                let eye = self.studio.tuned_eye()?;
                Some(Target::Eye(eye.name.clone()))
            }
            _ => self.selected().map(Target::Joint),
        }
    }

    pub(super) fn delete(&mut self) {
        if let Some(timeline) = self.timeline() {
            // Nobody means to cut off a limb there.
            return self.delete_key(timeline.frame.round() as u32);
        }
        self.stop_playing();
        if self.picks_strokes {
            if !self.studio.stroke_delete() {
                self.say("Click a stroke first, then delete it.");
            }
            self.stroke_under = None;
            self.changed = true;
            return;
        }
        if self.tool == Tool::Hair && self.studio.lock_delete() {
            self.changed = true;
            return;
        }
        if self.tool == Tool::Select && !self.studio.group().is_empty() {
            if !self.studio.delete_group() {
                self.say(
                    "Some of it has to stay. The body starts there, or it comes from another \
                     creature.",
                );
            }
            self.changed = true;
            return;
        }
        if matches!(self.tool, Tool::Select | Tool::Muscle) && self.studio.muscles().len() > 1 {
            if !self.studio.delete_muscles() {
                self.say("Some of these muscles come from another creature.");
            }
            self.changed = true;
            return;
        }
        match self.target_of_delete() {
            None => self.say(
                "Point at a joint, plate, eye, muscle, string, scar or lock of hair to delete it.",
            ),
            // The limb closes up. Cut takes off all that is beyond too.
            Some(Target::Joint(handle)) => {
                if self.studio.dissolve(handle) {
                    self.hovered = None;
                    self.changed = true;
                } else {
                    self.say(
                        "This joint has to stay. The body starts there, or it comes from another \
                         creature.",
                    );
                }
            }
            Some(target) => self.remove(target),
        }
    }

    /// Selects what a click on bare flesh means, or nothing beside the creature.
    pub(super) fn pick_flesh(&mut self) {
        self.changed = true;
        let before = self.tuned;
        self.studio.deselect();
        self.select(None);
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        if self.studio.web_under(eye, ray).is_some() {
            // The whole hand or fin first, and with another click this skin alone.
            let is_again = matches!(before, Some(Tunes::Fan | Tunes::Web));
            if !is_again && self.studio.pick_fan(eye, ray) {
                self.tuned = Some(Tunes::Fan);
            } else if self.studio.pick_web(eye, ray) {
                self.tuned = Some(Tunes::Web);
            }
        } else if self.studio.pick_mouth(eye, ray) {
            self.tuned = Some(Tunes::Mouth);
        } else {
            self.select(self.studio.handle_under(eye, ray, false));
            self.is_whole = true;
        }
    }

    /// Selects the web under a click of the Web tool. The line stays only for one that hits it.
    pub(super) fn pick_line_or_web(&mut self) {
        if self.is_on_line() {
            return;
        }
        self.changed = true;
        self.studio.drop_line();
        self.studio.deselect();
        self.select(None);
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        if self.studio.pick_web(eye, ray) {
            self.tuned = Some(Tunes::Web);
        }
    }

    /// The first joint of the limb that is selected as a whole, and not only one joint.
    pub(super) fn limb_in_hand(&self) -> Option<JointId> {
        let joint = self.selected().filter(|_| self.tool == Tool::Select)?;
        let first = self.studio.whole_limb(joint)?;
        (self.is_whole
            || self.studio.is_tucked(joint)
            || first == self.studio.handles()[joint].joint)
            .then_some(first)
    }

    /// The whole limb that is picked, if the pointer is on its flesh.
    pub(super) fn held_limb_under_cursor(&self) -> Option<JointId> {
        let limb = self.limb_in_hand().filter(|_| self.is_whole)?;
        let (at, _) = self.touch()?;
        let under = self.studio.whole_limb_at(&self.camera, at)?;
        let name = self.studio.armature().name(limb);
        matches!(under, Part::Limb(under) if *under == *name).then_some(limb)
    }

    /// The single joint that is picked, if the pointer is on the flesh around it.
    pub(super) fn held_joint_under_cursor(&self) -> Option<usize> {
        let is_alone = self.tool == Tool::Select && !self.is_whole;
        let joint = self.selected().filter(|_| is_alone)?;
        let ray = self.ray(self.cursor);
        let under = self.studio.handle_under(self.camera.eye(), ray, false);
        under.filter(|under| *under == joint)
    }

    /// Whether the pointer is on a muscle, an eye or skin between bones.
    pub(super) fn is_on_loose_part(&self) -> bool {
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        self.studio.strap_under(eye, ray).is_some()
            || self.studio.eye_under(eye, ray).is_some()
            || self.studio.web_under(eye, ray).is_some()
    }

    /// Selects the muscle under a click on a joint, or else the joint.
    pub(super) fn pick_muscle(&mut self) {
        let ray = self.ray(self.cursor);
        let under = self.studio.strap_under(self.camera.eye(), ray);
        self.select(None);
        match under {
            Some(name) => self.studio.pick_muscles(&name),
            None => {
                self.studio.deselect();
                self.select(self.marker_under_cursor());
            }
        }
    }

    /// Whether a drag makes something new, and not only picks up and changes what is there.
    pub(super) fn makes(&self) -> bool {
        self.modifiers.control_key() || self.modifiers.super_key()
    }

    /// Whether what is in hand jumps to whatever is under the pointer. The key that makes
    /// things does that when it goes down during a drag.
    pub(super) fn leaps(&mut self) -> bool {
        self.was_making &= self.makes();
        self.makes() && !self.was_making
    }

    /// Whether what is in hand should stay where it is.
    pub(super) fn is_still(&self) -> bool {
        !self.is_dragged || self.cursor == self.grabbed_at
    }

    /// Selects one part alone, or nothing.
    pub(super) fn pick_part(&mut self, part: Option<Part>) {
        self.studio.deselect();
        self.select(None);
        match part {
            Some(Part::Plate(name)) => self.studio.pick_plate(name),
            Some(Part::Joint(name)) => {
                self.selected = Some(name.to_string());
                self.is_whole = false;
            }
            Some(Part::Limb(name)) => {
                self.select(self.studio.limb_handle(&name));
                self.is_whole = true;
            }
            Some(Part::Strap(name)) => self.studio.pick_muscle(&name),
            None => {}
        }
        self.changed = true;
    }

    /// Makes the limb under the cursor like the one that is done. Returns false if there is
    /// none, or with another tool in hand.
    pub(super) fn press_duplicate(&mut self) -> bool {
        let limbs = self.limb_to_duplicate();
        if limbs.is_empty() {
            let at = self.place(self.cursor);
            let is_on_limb =
                self.tool == Tool::Duplicate && self.studio.limb_under(&self.camera, at).is_some();
            if is_on_limb {
                let why = match self.studio.finished() {
                    None => "Click the limb that is done first, without Shift.",
                    Some(first) if self.studio.is_hard(first) => {
                        "Shift-click another hard part, or a limb that has one."
                    }
                    Some(_) => "This is the limb that is done. Shift-click another one.",
                };
                self.say(self.keymap.tell(why));
            }
            return is_on_limb;
        }
        self.duplicate(&limbs);
        true
    }

    /// The muscle under the cursor that Shift adds to what is selected.
    fn muscle_to_add(&self) -> Option<Arc<str>> {
        let is_clear = matches!(self.tool, Tool::Select | Tool::Muscle)
            && (self.tool == Tool::Muscle || self.plate_under_cursor().is_none())
            && self.marker_under_cursor().is_none();
        let ray = self.ray(self.cursor);
        is_clear
            .then(|| self.studio.strap_under(self.camera.eye(), ray))
            .flatten()
    }

    /// Any other part under the cursor that Shift adds to what is selected.
    fn part_to_add(&self) -> Option<Part> {
        let (at, reach) = self.touch().filter(|_| self.tool == Tool::Select)?;
        let part = self.studio.part_at(&self.camera, at, Some(reach));
        let part = part.or_else(|| self.studio.whole_limb_at(&self.camera, at));
        // The body itself can't go as a whole, so there it is the joint that a click picks.
        part.or_else(|| {
            let ray = self.ray(self.cursor);
            let handle = self.studio.handle_under(self.camera.eye(), ray, false)?;
            Some(Part::Joint(self.studio.handle_name(handle).into()))
        })
    }

    /// Whether a press with Shift adds to what is selected instead of sliding the view.
    pub(super) fn can_add_part(&self) -> bool {
        self.muscle_to_add().is_some() || self.part_to_add().is_some()
    }

    /// Adds what is under the cursor to what is selected, or takes it out. Returns false
    /// if nothing is there, or with another tool in hand.
    pub(super) fn add_part(&mut self) -> bool {
        if let Some(name) = self.muscle_to_add() {
            self.stop_playing();
            let last = self.part_alone();
            if self.tool == Tool::Select && (last.is_some() || !self.studio.group().is_empty()) {
                let alone = self.studio.toggle_muscles_too(&name, last);
                self.settle_group(alone);
                return true;
            }
            self.select(None);
            self.studio.toggle_muscles(&name);
            self.changed = true;
            return true;
        }
        let Some(part) = self.part_to_add() else {
            return false;
        };
        self.stop_playing();
        let last = self.part_alone();
        self.studio.group_muscles();
        let alone = self.studio.toggle_part(part, last);
        self.settle_group(alone);
        true
    }

    /// The one part that is selected, if that is no muscle.
    pub(super) fn part_alone(&self) -> Option<Part> {
        let whole = self.limb_in_hand().filter(|_| self.is_whole);
        match (self.studio.picked(), whole, &self.selected) {
            (Some(plate), ..) => Some(Part::Plate(plate.clone())),
            (None, Some(limb), _) => Some(Part::Limb(self.studio.armature().name(limb).into())),
            (None, None, Some(joint)) => Some(Part::Joint(joint.as_str().into())),
            (None, None, None) => None,
        }
    }

    pub(super) fn select_box(&mut self) {
        let corners = [self.grabbed_at, self.cursor].map(|at| self.place(at));
        if self.tool == Tool::Muscle {
            self.studio.box_muscles(&self.camera, corners);
            self.select(None);
            self.changed = true;
            return;
        }
        let alone = self
            .studio
            .select_box(&self.camera, corners, self.show_bones);
        self.settle_group(alone);
    }

    /// Lets go of what was selected alone, now that there may be several.
    pub(super) fn settle_group(&mut self, alone: Option<Part>) {
        if self.studio.ungroup_muscles() {
            self.select(None);
        } else if self.studio.group().is_empty() {
            self.pick_part(alone);
        } else {
            self.studio.deselect_alone();
            self.select(None);
        }
        self.changed = true;
    }
}
