//! What lights up under the pointer, and which cursor it gets.

use super::*;

impl App {
    /// Works out what a drag from here would do, to show it.
    pub(super) fn point(&mut self) {
        self.hovered = None;
        self.grip = None;
        self.limit = None;
        self.splits = None;
        self.stroke_under = None;
        self.doomed.clear();
        self.hinted.clear();
        self.bulge_hint = None;
        self.held_knot = None;
        self.pointer = CursorIcon::Grab;
        // To a brush, Shift and Alt mean something else.
        let has_brush = (self.tool == Tool::Sculpt || self.paints()) && !self.picks_strokes;
        let has_brush =
            has_brush || self.combs() || self.paints_hair() || self.tool == Tool::Duplicate;
        let is_steering = self.is_steering() && !has_brush;
        let is_elsewhere = self.is_over_panel() || self.aim.is_some();
        if is_steering || self.playing.is_some() || is_elsewhere {
            return;
        }
        // A trim can start anywhere.
        if self.trims() || self.tool == Tool::Vein && self.makes() {
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.picks_strokes {
            let ray = self.ray(self.cursor);
            let under = self.studio.strokes_under(&self.camera, ray);
            self.stroke_under = under.first().copied();
            if self.stroke_under.is_some() {
                self.pointer = CursorIcon::Move;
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
            self.pointer = match self.is_on_skin() {
                true => CursorIcon::Copy,
                false => CursorIcon::Crosshair,
            };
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
            self.pointer = CursorIcon::Crosshair;
            if self.combs() || self.paints_hair() || self.styles_hair() {
                return;
            }
            self.pointer = match self.makes() && self.is_on_skin() {
                true => CursorIcon::Copy,
                false => CursorIcon::Default,
            };
            if self.makes() {
                return;
            }
            if self.studio.lock_dot_near(&self.camera, at, reach).is_some() {
                self.pointer = CursorIcon::Move;
            } else if self.studio.lock_near(&self.camera, at, reach).is_some() {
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
            } else {
                CursorIcon::Default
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
        if let (Tool::Cut, Some(handle)) = (self.tool, self.hovered) {
            self.doomed = self.studio.beyond(handle);
        }
        let ray = self.ray(self.cursor);
        if self.tool == Tool::Select {
            let eye = self.camera.eye();
            let is_on_part = || {
                self.studio.strap_under(eye, ray).is_some()
                    || self.studio.eye_under(eye, ray).is_some()
                    || self.studio.web_under(eye, ray).is_some()
            };
            if self.hovered.is_some() || is_on_part() {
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
                Tool::Pose | Tool::Stretch | Tool::Shape | Tool::Muscle | Tool::Fat => {
                    CursorIcon::Move
                }
                Tool::Fan if self.studio.feature() == Some(Feature::Mouth) => {
                    match self.studio.mouth_under(self.camera.eye(), ray) {
                        Some(true) => CursorIcon::Move,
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
                        None => CursorIcon::Copy,
                    }
                }
                Tool::Fan if self.studio.nose_under(self.camera.eye(), ray).is_some() => {
                    CursorIcon::Move
                }
                Tool::Fan if self.studio.is_on_fan(self.camera.eye(), ray) => CursorIcon::Move,
                Tool::Skin if !self.paints() => CursorIcon::PointingHand,
                Tool::Grow if self.makes() => CursorIcon::Copy,
                Tool::Grow if self.hovered.is_some() => CursorIcon::Move,
                Tool::Grow | Tool::String | Tool::Plate => CursorIcon::Default,
                Tool::Fan => CursorIcon::Copy,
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
            Tool::Select => !self.is_whole,
            tool => tool == Tool::Stretch,
        };
        self.selected().filter(|_| shows)
    }

    pub(super) fn split_under_cursor(&self) -> Option<usize> {
        let limb = self.limb_to_split()?;
        let (at, reach) = self.touch()?;
        // A joint that is there already comes first, and so do the arrows.
        let is_on_gizmo = self.tool == Tool::Select
            && match self.limb_in_hand() {
                Some(limb) => self.studio.limb_grip_near(limb, &self.camera, at, reach),
                None => self.studio.joint_grip_near(limb, &self.camera, at, reach),
            }
            .is_some();
        if is_on_gizmo || self.marker_under_cursor().is_some() {
            return None;
        }
        self.studio.joint_place_near(limb, &self.camera, at, reach)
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
