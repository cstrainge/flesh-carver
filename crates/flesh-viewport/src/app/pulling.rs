//! What a drag does, and what letting go of it does.

use super::*;

impl App {
    /// Whether the limb beyond a joint comes along. A key switches that around.
    pub(super) fn follow(&self) -> Follow {
        let is_switched = self.modifiers.control_key() || self.modifiers.super_key();
        if self.limb_follows != is_switched {
            Follow::Limb
        } else {
            Follow::Nothing
        }
    }

    /// Brings all selected parts along with the cursor.
    pub(super) fn pull_row(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            self.studio.row_drag(&self.camera, at);
            self.changed = true;
        }
    }

    pub(super) fn pull_group(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            self.studio.group_drag(&self.camera, at, self.follow());
            self.changed = true;
        }
    }

    /// Brings what the select tool holds to the cursor.
    pub(super) fn pull_part(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            if let Some(bends) = self.studio.bow_drag(at) {
                self.changed = true;
                if !bends {
                    self.say(BENDING_STAYS);
                }
                return;
            }
            if !self.studio.segment_drag(at)
                && !self.studio.joint_grip_drag(at, self.follow())
                && !self.studio.limb_drag(&self.camera, at)
            {
                self.studio.select_drag(&self.camera, at);
            }
            self.changed = true;
        }
    }

    /// Brings the mark on a joint's limits to the cursor.
    pub(super) fn pull_limit(&mut self) {
        if self.cursor == self.grabbed_at {
            return;
        }
        if let Some((at, _)) = self.touch() {
            if !self.studio.turn_drag(&self.camera, at) {
                self.say(TURNING_STAYS);
            }
            self.changed = true;
        }
    }

    /// Whether a drag has already brought everything to where the hand still is. Otherwise a
    /// hand that holds still would have the whole creature worked out again for every image.
    pub(super) fn rests(&mut self) -> bool {
        let hand = (self.cursor, self.modifiers, self.camera);
        let steps = match self.rested {
            Some((at, held, from, steps)) if (at, held, from) == hand => steps + 1,
            _ => 0,
        };
        self.rested = Some((hand.0, hand.1, hand.2, steps));
        steps >= SETTLING
    }

    /// Brings the joint in hand to the cursor.
    pub(super) fn pull(&mut self) {
        if self.is_still() {
            return;
        }
        // The key that makes a limb is still down.
        let follow = match self.was_making {
            true if self.limb_follows => Follow::Limb,
            true => Follow::Nothing,
            false => self.follow(),
        };
        let ray = self.ray(self.cursor);
        self.studio.pull(self.camera.eye(), ray, follow);
        self.hovered = self.studio.held();
        self.changed = true;
    }

    /// Brings the lump that is being moved to the cursor, if there is one.
    pub(super) fn pull_lump(&mut self) {
        if self.studio.is_moving_lump() && self.cursor != self.grabbed_at {
            let ray = self.ray(self.cursor);
            self.studio.sculpt_drag(self.camera.eye(), ray);
            self.grabbed_at = self.cursor;
            self.changed = true;
        }
    }

    pub(super) fn warn_of_lost_clay(&mut self) {
        if self.studio.is_sculpting_in_vain() {
            self.say(
                "Another part covers this skin at rest, so clay can't show here. \
                 Stretch that part away from it first.",
            );
        }
    }

    pub(super) fn pull_stroke(&mut self) {
        if self.is_dragged && self.cursor != self.grabbed_at {
            let ray = self.ray(self.cursor);
            self.studio.stroke_drag(&self.camera, ray);
            self.grabbed_at = self.cursor;
            self.changed = true;
        }
    }

    pub(super) fn pull_muscle(&mut self) {
        if self.is_still() {
            return;
        }
        if self.studio.is_sliding_bulge() {
            self.studio.bulge_drag(self.place(self.cursor));
            self.changed = true;
            return;
        }
        let ray = self.ray(self.cursor);
        self.studio.pull_muscle(self.camera.eye(), ray);
        self.changed = true;
    }

    pub(super) fn pull_strap(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            let leaps = self.leaps();
            self.studio.strap_drag(&self.camera, at, leaps);
            self.changed = true;
        }
    }

    pub(super) fn pull_muscles(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            let leaps = self.leaps();
            self.studio.muscles_drag(&self.camera, at, leaps);
            self.changed = true;
        }
    }

    pub(super) fn tune_sac(&mut self, tune: impl FnOnce(&mut Sac)) {
        self.stop_playing();
        let Some(mut sac) = self.studio.picked_sac().cloned() else {
            return;
        };
        tune(&mut sac);
        if !self.studio.set_sac(sac) {
            self.say("Something else in the creature's file sets this.");
        }
        self.tuning = Some(Tuning::Joint);
    }

    pub(super) fn pull_sac(&mut self) {
        if !self.is_dragged {
            return;
        }
        let ray = self.ray(self.cursor);
        if !self.studio.sac_drag(self.camera.eye(), ray) {
            self.say("Something else in the creature's file sets where this is.");
        }
        self.changed = true;
    }

    pub(super) fn pull_fat(&mut self) {
        if !self.is_dragged {
            return;
        }
        let ray = self.ray(self.cursor);
        let has_changed = self.studio.pull_fat(self.camera.eye(), ray);
        self.check_fat(has_changed);
        self.changed = true;
    }

    pub(super) fn pull_shape(&mut self) {
        if !self.is_dragged {
            return;
        }
        let ray = self.ray(self.cursor);
        if !self.studio.pull_shape(self.camera.eye(), ray) {
            self.say("Something else in the creature's file sets the shape here.");
        }
        self.changed = true;
    }

    pub(super) fn pull_eye(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.eye_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    pub(super) fn pull_face(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.face_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    pub(super) fn pull_tug(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.tug_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    pub(super) fn is_on_line(&self) -> bool {
        self.touch().is_some_and(|(at, reach)| {
            let near = self.studio.line_near(&self.camera, at, reach);
            near.is_some()
        })
    }

    /// Brings the web that comes out of a line to the pointer.
    pub(super) fn pull_line(&mut self) {
        if self.is_still() || self.studio.is_drawing_line() {
            return;
        }
        self.studio
            .web_line_drag(&self.camera, self.place(self.cursor));
        self.changed = true;
    }

    pub(super) fn pull_web(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.web_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    pub(super) fn pull_jaw(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.jaw_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    pub(super) fn pull_fan(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            self.studio.fan_drag(&self.camera, at);
            self.changed = true;
        }
    }

    pub(super) fn check_fat(&mut self, has_changed: bool) {
        if !has_changed {
            self.say("Something else in the creature's file sets how plump this is.");
        }
    }

    pub fn moved(&mut self, to: Point) {
        self.hear_move(to);
        if self.has_knob() {
            return self.turn_knob(to);
        }
        let mut from = std::mem::replace(&mut self.cursor, to);
        if self.aim.is_some() {
            return self.pull_light();
        }
        let Some((_, drag)) = self.drag else {
            return;
        };
        if !self.is_dragged {
            let shake = SHAKE * self.sheet.scale;
            let away = (to.x - self.pressed_at.x).hypot(to.y - self.pressed_at.y);
            self.is_dragged = away > shake;
            // Brushes work at once. The rest may still be a click.
            if !matches!(drag, Drag::Paint | Drag::Sculpt) && !self.plug_draws() {
                if !self.is_dragged {
                    return;
                }
                from = self.pressed_at;
            }
        }
        let height = f64::from(self.sheet.size[1]);
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let turn = [(dx / height) as f32, (dy / height) as f32];
        match drag {
            Drag::Orbit => {
                // All the way from the press, so that going back undoes it exactly.
                let by = [to.x - self.pressed_at.x, to.y - self.pressed_at.y];
                let scale = self.sheet.scale;
                self.steer(by.map(|way| (way / scale) as f32));
            }
            Drag::Pan => self.camera.pan(turn[0], turn[1]),
            Drag::Zoom => self.zoom(-ZOOM * turn[1]),
            Drag::Plug if self.plug_draws() => self.go_along(from, to),
            // Drawing moves what is in hand, so a fast mouse costs nothing extra.
            Drag::Joint
            | Drag::Muscle
            | Drag::Strap
            | Drag::Muscles
            | Drag::Fat
            | Drag::Plug
            | Drag::Sac
            | Drag::VeinLimb
            | Drag::Shape
            | Drag::Fan
            | Drag::Eye
            | Drag::Jaw
            | Drag::Web
            | Drag::Face
            | Drag::Tug
            | Drag::Part
            | Drag::Limit
            | Drag::Group
            | Drag::Row
            | Drag::Box
            | Drag::Bare
            | Drag::Stroke
            | Drag::Trim
            | Drag::Done => {}
            Drag::Sculpt if self.studio.is_moving_lump() => {}
            Drag::Line if !self.studio.is_drawing_line() => {}
            Drag::Paint | Drag::Sculpt | Drag::Plate | Drag::String | Drag::Lock | Drag::Line => {
                self.go_along(from, to);
            }
        }
    }

    /// Remembers all of the way that the pointer takes, for what draws.
    fn go_along(&mut self, from: Point, to: Point) {
        if self.trail.is_empty() {
            self.trail.push((from, self.pressed));
        }
        // One that has just left does not press like a mouse all of a sudden.
        if self.pen.is_some() {
            self.pressed = self.firmness();
        }
        self.trail.push((to, self.pressed));
    }

    /// Takes the brush along all that the pointer did since the last time. It waits for the
    /// next image, because a mouse can move far more often than there are images, and none of
    /// its moves may hold those up.
    pub(super) fn follow_trail(&mut self) {
        let trail = std::mem::take(&mut self.trail);
        let Some((_, drag)) = self.drag else {
            return;
        };
        let height = f64::from(self.sheet.size[1]);
        let mut spots = Vec::new();
        for ends in trail.windows(2) {
            let ((from, soft), (to, hard)) = (ends[0], ends[1]);
            let long = (to.x - from.x).hypot(to.y - from.y);
            if long == 0.0 {
                continue;
            }
            // A fast hand skips pixels. Fill in the path it took.
            let steps = (long / height * 250.0).ceil().max(1.0);
            let bend = Bend::new(self.heading, from, to);
            spots.extend((1..=steps as usize).map(|i| {
                let t = i as f64 / steps;
                (bend.at(t), soft + (hard - soft) * t as f32)
            }));
            self.heading = Some(bend.heading());
        }
        let Some((last, _)) = spots.last().copied() else {
            return;
        };
        match drag {
            Drag::Paint => {
                for (at, _) in spots {
                    self.studio.drag(self.camera.eye(), self.ray(at));
                }
            }
            Drag::Sculpt => {
                let rays = spots.into_iter().map(|(at, press)| (self.ray(at), press));
                let rays: Vec<_> = rays.collect();
                self.studio.sculpt_along(self.camera.eye(), &rays);
                self.warn_of_lost_clay();
            }
            Drag::String => {
                for (at, _) in spots {
                    // Only a new string needs all of the path.
                    if self.studio.is_pulling_string() || at == last {
                        let place = self.place(at);
                        self.studio.string_drag(&self.camera, place);
                    }
                }
            }
            Drag::Lock => {
                for (at, _) in spots {
                    // Only a new one needs all of the path.
                    if self.studio.is_pulling_lock() || at == last {
                        let place = self.place(at);
                        self.studio.lock_drag(&self.camera, place);
                    }
                }
            }
            Drag::Plug => {
                self.lead_plug(spots);
                self.warn_of_lost_clay();
            }
            Drag::Line => {
                for (at, _) in spots {
                    let place = self.place(at);
                    self.studio.web_line_drag(&self.camera, place);
                }
            }
            Drag::Plate => {
                for (at, _) in spots {
                    // Only drawing needs all of the path. Pushing goes straight there.
                    if self.studio.is_drawing_plate() || at == last {
                        let place = self.place(at);
                        self.studio.plate_drag(&self.camera, place);
                    }
                }
            }
            _ => return,
        }
        self.changed = true;
    }

    pub fn button(&mut self, button: MouseButton, is_down: bool) {
        self.under_pointer.set(None);
        self.hear(|| Step::Button(button, is_down));
        self.rested = None;
        self.follow_trail();
        if let Some(aim) = &self.aim {
            if is_down && !aim.is_held {
                self.finish_aim();
            }
            return;
        }
        match (is_down, self.drag) {
            (true, None) if !self.is_over_panel() => {
                self.pressed_at = self.cursor;
                self.is_dragged = false;
                self.heading = None;
                // Whoever works on the creature is done typing.
                self.leave_field();
                self.aside = [0.0; 2];
                if button == MouseButton::Left && self.holds.is_empty() {
                    self.lean();
                }
                let drag = match button {
                    MouseButton::Left if !self.holds.is_empty() => self.held_drag(),
                    MouseButton::Left
                        if self.modifiers.shift_key()
                            && (self.add_part() || self.press_duplicate()) =>
                    {
                        Drag::Done
                    }
                    // Beside the creature these turn and slide the view as ever.
                    MouseButton::Left
                        if (self.tool == Tool::Sculpt
                            || (self.tool == Tool::Scar || self.paints())
                                && self.modifiers.alt_key())
                            && (self.is_on_skin() || self.trims()) =>
                    {
                        self.press().unwrap_or(Drag::Orbit)
                    }
                    MouseButton::Left if self.paints_hair() && self.is_on_skin() => {
                        self.press().unwrap_or(Drag::Orbit)
                    }
                    MouseButton::Left if self.combs() && !self.modifiers.alt_key() => {
                        self.press().unwrap_or(match self.modifiers.shift_key() {
                            true => Drag::Pan,
                            false => Drag::Orbit,
                        })
                    }
                    _ if self.modifiers.shift_key() => Drag::Pan,
                    MouseButton::Left if self.modifiers.alt_key() => Drag::Orbit,
                    MouseButton::Left => self.press().unwrap_or(Drag::Orbit),
                    MouseButton::Right => Drag::Orbit,
                    MouseButton::Middle => Drag::Pan,
                };
                if drag == Drag::Orbit {
                    self.start_turn();
                }
                if drag == Drag::Pan {
                    self.aside = [0.0; 2];
                    let point = self.under_pointer();
                    self.camera.focus(point);
                }
                if matches!(drag, Drag::Orbit | Drag::Pan | Drag::Zoom) {
                    self.aside = [0.0; 2];
                    self.gliding = None;
                    self.pointer = CursorIcon::Grabbing;
                    self.hovered = None;
                    self.doomed.clear();
                }
                self.drag = Some((button, drag));
            }
            (false, Some((held, _))) if held == button => self.let_go(),
            _ => {}
        }
    }

    /// What a drag does with the keys that are down. A pen has no wheel and no other buttons,
    /// so this has to do for all of the view.
    pub(super) fn held_drag(&self) -> Drag {
        let has = |hold| self.holds.contains(&hold);
        match [has(Hold::Slide), has(Hold::Zoom)] {
            [true, true] => Drag::Orbit,
            [true, false] => Drag::Pan,
            [false, true] => Drag::Zoom,
            // Its own key turns the knob with or without a press.
            [false, false] => Drag::Done,
        }
    }

    /// Whether moving the pointer changes the brush. A stroke that has begun goes on.
    pub(super) fn has_knob(&self) -> bool {
        let is_free = matches!(self.drag, None | Some((_, Drag::Done)));
        let has_brush = matches!(
            self.tool,
            Tool::Sculpt | Tool::Scar | Tool::Mask | Tool::Hair
        );
        self.holds.contains(&Hold::Tune) && is_free && has_brush
    }

    /// Sideways for the size of the brush, up and down for its strength.
    pub(super) fn turn_knob(&mut self, to: Point) {
        let from = self.knob.replace(to).unwrap_or(to);
        let height = f64::from(self.sheet.size[1]);
        let [wider, stronger] = [to.x - from.x, from.y - to.y].map(|way| (way / height) as f32);
        if wider != 0.0 {
            self.resize((KNOB * wider).exp());
        }
        if stronger != 0.0 {
            self.strengthen(0.5 * KNOB * stronger);
        }
        self.redraw();
    }

    /// Whether the tool in hand takes hold of the edge from right beside the creature.
    fn takes_edge(&self) -> bool {
        match self.tool {
            Tool::Sculpt => !self.picks_strokes && !self.trims(),
            Tool::Shape | Tool::Pose | Tool::Fat | Tool::Scar => true,
            _ => self.paints(),
        }
    }

    /// Aims at the edge of the creature if the cursor only just missed it. Nobody hits an
    /// outline to the pixel, and the view should not turn for that.
    pub(super) fn lean(&mut self) {
        self.aside = [0.0; 2];
        if !self.takes_edge() || self.is_on_skin() || self.joint_under_cursor().is_some() {
            return;
        }
        // Clay on the skin makes the first guess a bit short at times.
        for _ in 0..3 {
            let Some([x, y]) = self.way_to_edge() else {
                break;
            };
            self.aside = [self.aside[0] + x, self.aside[1] + y];
            if self.aside[0].hypot(self.aside[1]) > (BESIDE + 2.0) * self.sheet.scale {
                break;
            }
            if self.is_on_skin() {
                return;
            }
        }
        self.aside = [0.0; 2];
    }

    /// How far and which way the creature is from where the cursor aims, in pixels.
    fn way_to_edge(&self) -> Option<[f64; 2]> {
        let flesh = self.studio.seen();
        let height = f64::from(self.sheet.size[1]);
        let scale = self.sheet.scale;
        // The image is flat, so toward its corners a pixel is a bit less.
        let spread = 2.0 * OrbitCamera::HALF_HEIGHT * (1.2 * BESIDE * scale / height) as f32;
        let near = flesh.beside_ray(self.camera.eye(), self.ray(self.cursor), spread)?;
        let away = |p: Vec3| flesh.distance(p).value;
        let far = away(near);
        let step = (0.1 * far).max(1e-4);
        let out = Vec3::from_array(
            [Vec3::X, Vec3::Y, Vec3::Z]
                .map(|way| away(near + way * step) - away(near - way * step)),
        );
        // In a bend the distance can grow faster than the way there, and the edge would seem to
        // be too far off.
        let steep = (out.length() / (2.0 * step)).max(1.0);
        let edge = near - out.normalize_or_zero() * (far / steep);
        let [from, to] = [near, edge].map(|p| self.camera.locate(p));
        let [x, y] = [to[0] - from[0], from[1] - to[1]].map(|by| f64::from(by) * height);
        let long = x.hypot(y);
        // A bit further in, or it would slip off again.
        let further = 1.0 + 2.0 * scale / long.max(0.1);
        (long <= BESIDE * scale).then_some([x * further, y * further])
    }

    pub(super) fn is_on_skin(&self) -> bool {
        let ray = self.ray(self.cursor);
        let flesh = self.studio.seen();
        flesh.raycast(self.camera.eye(), ray).is_some()
    }

    /// Whether a drag gives hair its look.
    pub(super) fn styles_hair(&self) -> bool {
        let is_held = self.modifiers.shift_key() && !self.has_command();
        self.tool == Tool::Hair && self.studio.styles_hair() && !is_held
    }

    /// Whether a drag combs hair, or goes over it with a brush as wide. Shift does that for as
    /// long as it is held.
    pub(super) fn combs(&self) -> bool {
        let is_held = self.modifiers.shift_key() && !self.has_command();
        self.tool == Tool::Hair && (self.studio.combs() || self.studio.styles_hair() || is_held)
    }

    /// Whether a drag grows hair, or takes it off while Alt is held.
    pub(super) fn paints_hair(&self) -> bool {
        self.tool == Tool::Hair && self.studio.paints_hair() && !self.combs()
    }

    /// Finishes the drag that is going on, if any.
    pub(super) fn let_go(&mut self) {
        self.finish_drag();
        self.aside = [0.0; 2];
        if let Some(rename) = self.renamed.take() {
            self.act(rename);
        }
    }

    /// Ends the drag that is going on as if it had never been.
    pub(super) fn put_back(&mut self) {
        match self.drag {
            Some((_, Drag::Box)) => self.drag = None,
            Some((_, Drag::Plug)) => {
                self.drag = None;
                self.stop_plug();
            }
            Some((MouseButton::Left, _)) if self.is_dragged => {
                let before = self.studio.place();
                self.let_go();
                if self.studio.place() != before {
                    self.studio.undo();
                }
                self.changed = true;
            }
            _ => {}
        }
    }

    pub(super) fn finish_drag(&mut self) {
        // Turning the view keeps what is selected. A click on nothing does not.
        if matches!(self.drag, Some((MouseButton::Left, Drag::Orbit))) && !self.is_dragged {
            if self.tool == Tool::Select {
                self.pick_flesh();
            } else if !self.is_on_skin() {
                self.pick_part(None);
            }
        }
        self.turn = None;
        match self.drag.take() {
            Some((_, Drag::Joint)) => {
                self.pull();
                // The end of a new limb is what to work on next.
                // After a pose it is the joint that bent, to set its tone.
                let held = self.studio.held();
                let solid = held.filter(|_| self.tool == Tool::Pose);
                let solid = solid.and_then(|held| self.studio.bend_of_solid(held));
                if let Some(held) = self.studio.most_bent().or(solid).or(held) {
                    self.select(Some(held));
                } else if !self.is_dragged && self.selected.is_none() {
                    let ray = self.ray(self.cursor);
                    self.select(self.studio.handle_under(self.camera.eye(), ray, false));
                }
                self.studio.drop_joint();
                // A click on the flesh is for the whole limb.
                if self.tool == Tool::Select
                    && !self.is_dragged
                    && self.joint_under_cursor().is_none()
                {
                    self.pick_flesh();
                }
            }
            Some((_, Drag::Sac)) => {
                self.pull_sac();
                self.studio.sac_release();
                self.changed = true;
            }
            Some((_, Drag::Plug)) => self.release_plug(),
            Some((_, Drag::Fat)) => {
                self.pull_fat();
                self.studio.release_fat()
            }
            Some((_, Drag::Shape)) => {
                self.pull_shape();
                self.studio.release_shape()
            }
            Some((_, Drag::Eye)) => {
                self.pull_eye();
                self.studio.eye_release();
            }
            Some((_, Drag::Face)) => {
                self.pull_face();
                self.studio.face_release();
                // The panel has the slider that it speaks of.
                if !self.is_dragged {
                    match &self.face {
                        Some(FacePart::Jaw(_)) => {
                            self.say("Drag the jaw to open it, or use the Jaw slider on the right.")
                        }
                        Some(FacePart::Lids(_)) => self.say(
                            "Drag the lid to open or shut it, or use the Eyelids slider on the right.",
                        ),
                        Some(FacePart::Ball(_)) => self.say("Drag the eye to turn it."),
                        None => {}
                    }
                }
            }
            Some((_, Drag::Tug)) => {
                self.pull_tug();
                self.studio.tug_release();
            }
            Some((_, Drag::Web)) => {
                self.pull_web();
                self.studio.web_release();
                if self.is_dragged {
                    self.studio.deselect();
                    self.select(None);
                    self.tuned = Some(Tunes::Web);
                } else if self.tool == Tool::Web {
                    self.pick_line_or_web();
                } else {
                    self.pick_flesh();
                }
            }
            Some((_, Drag::Line)) => {
                self.pull_line();
                match self.studio.web_line_release() {
                    Webbed::Line => {
                        self.studio.deselect();
                        self.select(None);
                        self.say("Now drag the line, and the web comes out of it.");
                    }
                    Webbed::Web => {
                        self.studio.deselect();
                        self.select(None);
                        self.tuned = Some(Tunes::Web);
                    }
                    Webbed::TooShort if !self.is_dragged => self.pick_line_or_web(),
                    Webbed::TooShort if self.studio.has_line() => {
                        self.say("Drag the line farther to pull a web out of it.");
                    }
                    Webbed::TooShort => self.say("Draw a longer line on the skin."),
                    Webbed::Refused => {
                        self.say("There is no way to hang a web here. Try another line.");
                    }
                }
            }
            Some((_, Drag::Jaw)) => {
                self.pull_jaw();
                self.studio.jaw_release();
            }
            Some((_, Drag::Fan)) => {
                self.pull_fan();
                if !self.studio.fan_release() {
                    self.say("Drag it out of the body, and let go when it is big enough.");
                }
            }
            Some((_, Drag::Muscle)) => {
                self.pull_muscle();
                self.studio.release_muscle()
            }
            Some((_, Drag::Strap)) => {
                self.pull_strap();
                let strung = self.studio.strap_release();
                if strung == Strung::Fine && !self.is_dragged {
                    let before = std::mem::take(&mut self.muscles_before);
                    self.studio.click_muscle(&before);
                } else if strung == Strung::TooShort && !self.is_dragged {
                    self.pick_muscle();
                } else if strung == Strung::TooShort {
                    self.say("Drag it to another place on the body to string a muscle.");
                }
            }
            Some((_, Drag::Muscles)) => {
                self.pull_muscles();
                let laid = self.studio.muscles_release();
                if laid == Strung::TooShort && !self.is_dragged {
                    self.pick_muscle();
                } else if laid == Strung::TooShort {
                    self.say("Drag farther over the body to lay these muscles.");
                }
            }
            Some((_, Drag::Lock)) => {
                let pulled = self.studio.hair_click(&self.camera);
                if pulled == Pulled::Full {
                    self.say("That is all the hair a creature can have. Use fewer, thicker locks.");
                } else if !matches!(self.studio.hair_way(), HairWay::Pull | HairWay::Feathers)
                    || self.modifiers.shift_key()
                {
                    // Only a click with a bare hand picks a lock.
                } else if !self.is_dragged {
                    if let Some((at, reach)) = self.touch() {
                        self.studio.pick_lock(&self.camera, at, reach);
                    }
                } else if pulled == Pulled::TooShort {
                    self.say(if self.studio.pulls_feathers() {
                        "Drag farther out of the limb to pull feathers."
                    } else {
                        "Drag farther to pull a lock of hair out of the skin."
                    });
                }
                self.changed = true;
            }
            Some((_, Drag::Paint)) => self.studio.release(),
            Some((_, Drag::VeinLimb)) => {
                if self.is_dragged {
                    let key = self.keymap.make();
                    self.say(format!("Hold {key} and drag to draw a vein here."));
                } else {
                    let ray = self.ray(self.cursor);
                    self.studio.vein_limb_press(self.camera.eye(), ray);
                }
            }
            Some((_, Drag::Stroke)) => {
                self.pull_stroke();
                self.studio.stroke_release();
                if self.is_repeat && !self.is_dragged {
                    let ray = self.ray(self.cursor);
                    self.studio.pick_stroke(&self.camera, ray);
                }
                self.changed = true;
            }
            Some((_, Drag::Trim)) => {
                let ends = [self.grabbed_at, self.cursor].map(|at| self.ray(at));
                let is_cut = self.is_dragged
                    && self.studio.trim(&self.camera, ends, self.digs()) == Trimmed::Fine;
                if !is_cut {
                    self.say("Drag a line right across what you want to cut off.");
                }
                self.changed = true;
            }
            Some((_, Drag::Sculpt)) => {
                self.pull_lump();
                self.studio.sculpt_release();
                // The scales themselves show where the paint is.
                self.studio.show_masks(self.tool == Tool::Mask);
            }
            Some((_, Drag::Part)) => {
                self.pull_part();
                if self.studio.bow_release() {
                    return;
                }
                if !self.studio.segment_release()
                    && !self.studio.joint_grip_release()
                    && !self.studio.limb_release()
                {
                    self.studio.select_release();
                }
                if self.held_joint_under_cursor().is_some()
                    && !self.is_dragged
                    && self.grip.is_none()
                    && self.joint_under_cursor().is_none()
                {
                    self.pick_flesh();
                }
            }
            Some((_, Drag::Limit)) => {
                self.pull_limit();
                self.studio.turn_release();
            }
            Some((_, Drag::Group)) => {
                self.pull_group();
                if let Some(part) = self.studio.group_release() {
                    self.pick_part(Some(part));
                }
            }
            Some((_, Drag::Row)) => {
                self.pull_row();
                self.studio.row_release();
            }
            Some((_, Drag::Box)) => self.select_box(),
            Some((_, Drag::Bare)) if self.tool == Tool::Web => {
                if self.is_dragged {
                    let key = self.keymap.make();
                    self.say(format!("Hold {key} to draw a line for a web here."));
                } else {
                    self.pick_line_or_web();
                }
            }
            Some((_, Drag::Bare)) if self.is_dragged => {
                let key = self.keymap.make();
                self.say(match self.tool {
                    Tool::Grow => format!("Hold {key} and drag to pull a new limb out here."),
                    Tool::Plate if self.studio.draws_ribs() => {
                        format!("Hold {key} and draw to make a rib here.")
                    }
                    Tool::Plate => format!("Hold {key} and draw to make a plate here."),
                    Tool::Hair if self.studio.pulls_feathers() => {
                        format!("Hold {key} and drag to pull feathers out here.")
                    }
                    Tool::Hair => format!("Hold {key} and drag to pull a lock of hair out here."),
                    Tool::Fan => self.how_to_add(),
                    _ => format!("Hold {key} and drag to make a muscle here."),
                });
            }
            Some((_, Drag::Bare)) if self.tool == Tool::Grow => {
                let ray = self.ray(self.cursor);
                let under = self.studio.handle_under(self.camera.eye(), ray, false);
                self.select(under);
            }
            Some((_, Drag::Bare)) if self.tool == Tool::Plate => {}
            Some((_, Drag::Bare)) if self.tool == Tool::Hair => {
                self.studio.drop_lock();
                self.changed = true;
            }
            Some((_, Drag::Bare)) if self.tool == Tool::Fan => self.say(self.how_to_add()),
            Some((_, Drag::Bare)) => self.pick_muscle(),
            Some((_, Drag::Plate)) => self.studio.plate_release(),
            Some((_, Drag::String)) => self.tie_string(),
            _ => return,
        }
        self.changed = true;
    }

    /// How the Pieces tool puts what it holds here.
    fn how_to_add(&self) -> String {
        let key = self.keymap.make();
        match self.studio.feature() {
            Some(Feature::Eye) => format!("Hold {key} and click to open an eye here."),
            Some(Feature::Mouth) => {
                format!("Hold {key} and click the end of a limb to cut a mouth.")
            }
            None => {
                let piece = self.studio.piece().map(crate::settings::piece_label);
                let piece = piece.unwrap_or("piece".to_owned()).to_lowercase();
                format!("Hold {key} and drag to pull a new {piece} out here.")
            }
        }
    }

    /// Lets go of a string, and says why if it does not hold.
    pub(super) fn tie_string(&mut self) {
        let Some((at, reach)) = self.touch() else {
            return;
        };
        match self.studio.string_release(&self.camera, at, reach) {
            Tied::Fine => {}
            Tied::Held => {
                self.say("Held at its fullest. Drag a plate where it belongs, then press Play.");
            }
            Tied::NeedsKey => {
                let key = self.keymap.make();
                self.say(format!(
                    "Hold {key} and drag to pull a new string from here."
                ));
            }
            Tied::Unheard => self.say("Drag it across the plates that should move with it."),
            Tied::NoPlate => {
                self.say("Strings pull plates. Drop it on one, or draw one with Plate first.");
            }
            Tied::Tangled => {
                self.say("Those two are tied already, or would chase each other in circles.");
            }
        }
    }
}
