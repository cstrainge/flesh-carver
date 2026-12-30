//! What lights up under the pointer, and which cursor it gets.

use super::*;

impl App {
    /// Works out what a drag from here would do, to show it. The pointer is an open hand
    /// wherever a drag turns the view, and nowhere else.
    pub(super) fn point(&mut self) {
        self.point_at();
        let is_free = !self.is_steering() && self.playing.is_none();
        let is_here = !self.is_over_panel() && self.aim.is_none();
        let is_boxing = self.tool == Tool::Select && self.makes() && self.splits.is_none();
        if is_boxing && is_free && is_here {
            self.pointer = CursorIcon::Crosshair;
        }
        let is_adding = self.modifiers.shift_key() && self.holds.is_empty();
        if is_adding && is_here && self.playing.is_none() && self.can_add_part() {
            self.pointer = CursorIcon::PointingHand;
        }
    }

    fn point_at(&mut self) {
        self.hovered = None;
        self.grip = None;
        self.limit = None;
        self.face = None;
        self.splits = None;
        self.bends = None;
        self.stroke_under = None;
        self.doomed.clear();
        self.hinted.clear();
        self.bulge_hint = None;
        self.held_knot = None;
        self.aside = [0.0; 2];
        self.pointer = CursorIcon::Grab;
        // To a brush, Shift and Alt mean something else.
        let is_other = (self.tool == Tool::Scar || self.paints())
            && self.modifiers.alt_key()
            && !self.modifiers.shift_key();
        let has_brush = (self.tool == Tool::Sculpt || is_other) && !self.picks_strokes;
        let has_brush =
            has_brush || self.combs() || self.paints_hair() || self.tool == Tool::Duplicate;
        let is_steering = self.is_steering() && !has_brush;
        let is_elsewhere = self.is_over_panel() || self.aim.is_some();
        if is_steering || self.playing.is_some() || is_elsewhere {
            return;
        }
        self.lean();
        // A trim can start anywhere.
        if self.trims() {
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.tool == Tool::Vein && self.makes() {
            if self.is_on_skin() {
                self.pointer = CursorIcon::Crosshair;
            }
            return;
        }
        if self.picks_strokes {
            let ray = self.ray(self.cursor);
            let under = self.studio.strokes_under(&self.camera, ray);
            self.stroke_under = under.first().copied();
            if self.stroke_under.is_some() {
                self.pointer = CursorIcon::Move;
            } else if self.tool == Tool::Vein && self.is_on_skin() {
                self.pointer = CursorIcon::Default;
            }
            return;
        }
        if let Some(string) = self.string_under_cursor() {
            let twin = string.name.and_then(|name| self.studio.other_string(&name));
            let twin = twin.and_then(|twin| {
                let mut strings = self.studio.strings(&self.camera).into_iter();
                strings.find(|string| string.name.as_ref() == Some(&twin))
            });
            let twin = twin.and_then(|string| string.bead);
            self.doomed = string.bead.into_iter().chain(twin).collect();
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if matches!(self.tool, Tool::Plate | Tool::String) && self.makes() {
            let is_on_beat = || {
                self.tool == Tool::String
                    && self
                        .touch()
                        .is_some_and(|(at, reach)| self.studio.beat_near(at, reach).is_some())
            };
            if self.is_on_skin() || is_on_beat() {
                self.pointer = CursorIcon::Copy;
            }
            return;
        }
        if self.tool == Tool::String
            && let Some((at, reach)) = self.touch()
        {
            if self.studio.beat_near(at, reach).is_some() {
                self.pointer = CursorIcon::PointingHand;
                return;
            }
            if self.studio.is_on_bead(&self.camera, at, reach) {
                self.pointer = CursorIcon::ResizeHorizontal;
                return;
            }
            if self.marker_under_cursor().is_none()
                && let Some(plate) = self.plate_under_cursor()
            {
                self.pointer = if self.studio.can_teach(&plate) {
                    CursorIcon::Move
                } else {
                    CursorIcon::PointingHand
                };
                return;
            }
        }
        if self.tool == Tool::Duplicate {
            if !self.limb_to_duplicate().is_empty() {
                self.pointer = match self.modifiers.shift_key() {
                    true => CursorIcon::Copy,
                    false => CursorIcon::PointingHand,
                };
            } else if !self.modifiers.shift_key() && !self.modifiers.alt_key() && self.is_on_skin()
            {
                self.pointer = CursorIcon::Default;
            }
            return;
        }
        if self.tool == Tool::Fuse {
            if self.meeting_under_cursor().is_some() {
                self.pointer = CursorIcon::PointingHand;
            }
            return;
        }
        if let Some((lock, along)) = self.lock_under_cursor() {
            let ends = self.studio.lock_lines(Some(lock)).into_iter();
            // Only what is past the cut.
            self.doomed = ends
                .flat_map(|line| line.into_iter().skip((along * 15.0) as usize))
                .collect();
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.tool == Tool::Hair
            && let Some((at, reach)) = self.touch()
        {
            let is_on_lock = self.studio.lock_near(&self.camera, at, reach).is_some();
            let is_on_skin = self.is_on_skin();
            let is_brush = self.combs() || self.paints_hair() || self.styles_hair();
            if is_brush && (is_on_lock || is_on_skin) {
                self.pointer = CursorIcon::Crosshair;
            } else if is_on_skin {
                self.pointer = match self.makes() {
                    true => CursorIcon::Copy,
                    false => CursorIcon::Default,
                };
            }
            if is_brush || self.makes() {
                return;
            }
            if self.studio.lock_dot_near(&self.camera, at, reach).is_some() {
                self.pointer = CursorIcon::Move;
            } else if is_on_lock {
                self.pointer = CursorIcon::PointingHand;
            }
            return;
        }
        if self.tool == Tool::Web {
            let is_on_line = self.is_on_line();
            self.pointer = if self.makes() && self.is_on_skin() {
                CursorIcon::Copy
            } else if !self.makes() && (is_on_line || self.web_under_cursor().is_some()) {
                CursorIcon::Move
            } else if self.is_on_skin() {
                CursorIcon::Default
            } else {
                CursorIcon::Grab
            };
            return;
        }
        if let Some(scar) = self.scar_under_cursor() {
            self.doomed = scar;
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.tool == Tool::Cut
            && self.marker_under_cursor().is_none()
            && let Some(plate) = self.plate_under_cursor()
        {
            self.doomed = self.studio.plate_outline(&plate);
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if let Some(strap) = self.strap_under_cursor() {
            let twin = self.studio.other_strap(&strap);
            let both = [Some(strap), twin].into_iter().flatten();
            self.doomed = both
                .flat_map(|strap| self.studio.strap_line(&strap))
                .collect();
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.tool == Tool::Cut
            && let Some(web) = self.web_under_cursor()
        {
            self.doomed = self.studio.web_edge(&web);
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        self.limit = self.limit_under_cursor();
        if self.limit.is_some() {
            self.pointer = CursorIcon::Move;
            return;
        }
        if matches!(self.tool, Tool::Muscle | Tool::Select)
            && let Some((at, reach)) = self.touch()
            && let Some(hold) = self.muscle_hold(at, reach)
        {
            match hold {
                MuscleHold::Knot(kind) => self.held_knot = Some(kind),
                MuscleHold::Grip(grip) => self.grip = Some(grip),
            }
            self.pointer = match hold {
                MuscleHold::Knot(KnotKind::Spare(_)) => CursorIcon::Copy,
                MuscleHold::Knot(KnotKind::Thick(_)) => CursorIcon::ResizeNwSe,
                MuscleHold::Knot(KnotKind::Wide) => CursorIcon::ResizeHorizontal,
                MuscleHold::Grip(grip) => pointer_on(grip),
                MuscleHold::Knot(_) => CursorIcon::Move,
            };
            return;
        }
        if self.tool == Tool::Muscle && self.makes() {
            self.pointer = match self.is_on_skin() {
                true => CursorIcon::Copy,
                false => CursorIcon::Crosshair,
            };
            return;
        }
        if self.tool == Tool::Muscle
            && let Some((at, reach)) = self.touch()
        {
            self.find_bulge_hint();
            if let Some(name) = self.studio.hinted_muscle(&self.camera, at, reach) {
                self.hinted = self.studio.dots_of(&name);
                if self
                    .studio
                    .is_near_dot(&self.hinted, &self.camera, at, reach)
                {
                    self.pointer = CursorIcon::Move;
                    return;
                }
            }
            if self.limb_bulge_near(at, reach).is_some() {
                self.pointer = CursorIcon::Move;
                return;
            }
            if self.studio.is_on_muscle(&self.camera, at) {
                self.pointer = CursorIcon::Move;
                return;
            }
        }
        self.splits = self.split_under_cursor();
        if self.splits.is_some() {
            self.pointer = CursorIcon::Copy;
            return;
        }
        self.bends = self.bend_under_cursor();
        if self.bends.is_some() {
            self.pointer = CursorIcon::Move;
            return;
        }
        if let Some((at, reach)) = self.touch() {
            self.grip = match self.tool {
                Tool::Select if !self.studio.group().is_empty() => {
                    self.studio.group_grip_near(&self.camera, at, reach)
                }
                Tool::Select => self.gizmo_under(at, reach).map(|(_, grip)| grip),
                Tool::Plate => self.studio.corner_near(&self.camera, at, reach),
                _ => None,
            };
            if let Some(grip) = self.grip {
                self.pointer = pointer_on(grip);
                return;
            }
        }
        if self.tool == Tool::Select && self.plate_under_cursor().is_some() {
            self.pointer = CursorIcon::Move;
            return;
        }
        if self.tool == Tool::Plate && self.plate_under_cursor().is_some() {
            self.pointer = CursorIcon::ResizeVertical;
            return;
        }
        self.hovered = self.joint_under_cursor();
        let pulls_skin = self.studio.shaped().is_some() && self.studio.pulls_skin();
        if self.tool == Tool::Pose && self.hovered.is_none() && !pulls_skin {
            let ray = self.ray(self.cursor);
            if !self.studio.is_on_tug(&self.camera, ray) {
                self.face = self.studio.face_kind(&self.camera, ray);
            }
        }
        if let (Tool::Cut, Some(handle)) = (self.tool, self.hovered) {
            self.doomed = self.studio.beyond(handle);
        }
        let ray = self.ray(self.cursor);
        if self.tool == Tool::Select {
            if self.hovered.is_some()
                || self.is_on_loose_part()
                || self.held_limb_under_cursor().is_some()
                || self.held_joint_under_cursor().is_some()
            {
                self.pointer = CursorIcon::Move;
            }
            return;
        }
        let is_on_flesh = || self.studio.seen().raycast(self.camera.eye(), ray).is_some();
        if self.hovered.is_some() || is_on_flesh() {
            let is_on_muscle = self.tool == Tool::Muscle
                && (self.studio.has_muscle_under(self.camera.eye(), ray)
                    || self.touch().is_some_and(|(at, reach)| {
                        self.studio.is_on_strap(&self.camera, at, reach, false)
                    }));
            self.pointer = match self.tool {
                Tool::Muscle if !is_on_muscle => CursorIcon::Default,
                Tool::Pose
                | Tool::Stretch
                | Tool::Shape
                | Tool::Muscle
                | Tool::Fat
                | Tool::Plug(_) => CursorIcon::Move,
                Tool::Fan if self.studio.feature() == Some(Feature::Mouth) => {
                    let eye = self.camera.eye();
                    match self.studio.mouth_under(eye, ray) {
                        Some(true) if self.studio.is_on_mouth_corner(eye, ray) => CursorIcon::Grab,
                        Some(true) => CursorIcon::Move,
                        _ if !self.makes() => CursorIcon::Default,
                        Some(false) => CursorIcon::Copy,
                        None => CursorIcon::NotAllowed,
                    }
                }
                Tool::Fan if self.studio.feature() == Some(Feature::Eye) => {
                    match self.studio.eye_under(self.camera.eye(), ray) {
                        Some(_) if self.studio.is_on_edge(self.camera.eye(), ray) => {
                            CursorIcon::Grab
                        }
                        Some(_) => CursorIcon::Move,
                        None if self.makes() => CursorIcon::Copy,
                        None => CursorIcon::Default,
                    }
                }
                Tool::Fan if self.makes() => CursorIcon::Copy,
                Tool::Fan if self.studio.nose_under(self.camera.eye(), ray).is_some() => {
                    CursorIcon::Move
                }
                Tool::Fan if self.studio.is_on_fan(self.camera.eye(), ray) => CursorIcon::Move,
                Tool::Skin if !self.paints() => CursorIcon::PointingHand,
                Tool::Grow if self.makes() => CursorIcon::Copy,
                Tool::Grow if self.hovered.is_some() => CursorIcon::Move,
                Tool::Grow | Tool::String | Tool::Plate | Tool::Fan => CursorIcon::Default,
                Tool::Select
                | Tool::Web
                | Tool::Skin
                | Tool::Scar
                | Tool::Sculpt
                | Tool::Vein
                | Tool::Mask
                | Tool::Hair
                | Tool::Cut
                | Tool::Fuse
                | Tool::Duplicate => CursorIcon::Crosshair,
            };
        }
    }

    /// A joint of the limb that shows places for more joints.
    pub(super) fn limb_to_split(&self) -> Option<usize> {
        let shows = match self.tool {
            Tool::Select => self.makes(),
            tool => tool == Tool::Stretch,
        };
        self.selected().filter(|_| shows)
    }

    pub(super) fn split_under_cursor(&self) -> Option<usize> {
        let limb = self.limb_to_split()?;
        let (at, reach) = self.touch()?;
        if self.is_beside_dots(limb) {
            return None;
        }
        self.studio.joint_place_near(limb, &self.camera, at, reach)
    }

    /// Whether something comes before the dots along a limb here: a joint that is there
    /// already, or the arrows.
    fn is_beside_dots(&self, limb: usize) -> bool {
        let Some((at, reach)) = self.touch() else {
            return true;
        };
        let is_on_gizmo = self.tool == Tool::Select
            && match self.limb_in_hand() {
                Some(limb) => self.studio.limb_grip_near(limb, &self.camera, at, reach),
                None => self.studio.joint_grip_near(limb, &self.camera, at, reach),
            }
            .is_some();
        is_on_gizmo || self.marker_under_cursor().is_some()
    }

    /// A joint of the limb that shows the dots that bend its bones.
    pub(super) fn limb_to_bend(&self) -> Option<usize> {
        let shows = self.tool == Tool::Select && !self.makes() && self.studio.group().is_empty();
        self.selected().filter(|_| shows)
    }

    pub(super) fn bend_under_cursor(&self) -> Option<usize> {
        let limb = self.limb_to_bend()?;
        let (at, reach) = self.touch()?;
        if self.is_beside_dots(limb) {
            return None;
        }
        self.studio.bow_dot_near(limb, &self.camera, at, reach)
    }

    /// Takes hold of the middle of a bone. A second click there makes it straight.
    pub(super) fn press_bend(&mut self) -> Option<Drag> {
        let end = self.bend_under_cursor()?;
        let (at, reach) = self.touch()?;
        let now = self.now();
        let is_second = self
            .bent_at
            .take()
            .is_some_and(|(last, when)| last == end && now - when < DOUBLE);
        if is_second {
            if !self.studio.straighten(end, false) {
                self.say(BENDING_STAYS);
            }
            self.changed = true;
            return Some(Drag::Done);
        }
        if !self.studio.bow_press(end, &self.camera, at, reach) {
            return None;
        }
        self.bent_at = Some((end, now));
        self.bends = Some(end);
        self.grabbed_at = self.cursor;
        Some(Drag::Part)
    }

    /// Puts a new joint in the bone under the cursor, and takes hold of it.
    pub(super) fn press_split(&mut self) -> Option<Drag> {
        let end = self.split_under_cursor()?;
        let Some(new) = self.studio.split(end) else {
            self.say("This limb cannot get another joint. Its bones are curved, or it comes from another creature.");
            return Some(Drag::Done);
        };
        self.changed = true;
        let ray = self.ray(self.cursor);
        self.studio.grab(new, &self.camera, ray, Tool::Stretch);
        self.select(Some(new));
        self.hovered = Some(new);
        self.grabbed_at = self.cursor;
        Some(Drag::Joint)
    }

    /// Makes a corner a point, or smooth again, if this is the second click on it.
    pub(super) fn double_click(&mut self) -> bool {
        let now = self.now();
        let before = self.clicked.take();
        let Some((at, reach)) = self.touch() else {
            return false;
        };
        let grip = self.studio.corner_near(&self.camera, at, reach);
        // The gizmo's arrows and ring lie over the plate too.
        let is_on_plate = grip.is_none()
            && self.tool == Tool::Select
            && self.studio.grip_near(&self.camera, at, reach).is_none()
            && self.plate_under_cursor().is_some();
        if !is_on_plate && !matches!(grip, Some(Grip::Corner(_))) {
            return false;
        }
        let is_second = before.is_some_and(|(last, place, when)| {
            let away = (place[0] - at[0]).hypot(place[1] - at[1]);
            last == grip && away < reach && now - when < DOUBLE
        });
        if !is_second {
            self.clicked = Some((grip, at, now));
            return false;
        }
        self.changed = true;
        if let Some(Grip::Corner(index)) = grip {
            return self.studio.sharpen_corner(index);
        }
        let is_punched = self.studio.punch_hole(&self.camera, at);
        if !is_punched {
            self.say("There is no room for a hole here.");
        }
        is_punched
    }
}
