//! Turning the view, and moving the light.

use super::*;

impl App {
    pub(super) fn reset_view(&mut self) {
        // The creature may have outgrown its first view.
        let fit = OrbitCamera::framing(self.studio.seen().bounding_sphere());
        let fit = self.framed(OrbitCamera {
            yaw: self.home.yaw,
            pitch: self.home.pitch,
            ..fit
        });
        // What shows alone is worth a closer look.
        let is_alone = self.studio.isolated().is_some();
        let to = if is_alone || fit.distance > self.home.distance {
            fit
        } else {
            self.home
        };
        self.glide_to(to, None);
    }

    /// Gets ready to turn the view with a drag of the pointer.
    pub(super) fn start_turn(&mut self) {
        let ray = self.ray(self.cursor);
        let under = self.studio.seen().raycast(self.camera.eye(), ray);
        let around = under.unwrap_or_else(|| self.pivot());
        let height = f64::from(self.sheet.size[1]) / self.sheet.scale;
        self.turn = Some(Turn::new(self.camera, around, TURN / height as f32, None));
    }

    /// What the view turns around unless the pointer is on something: what is selected if
    /// it can be seen, or else the middle of what is framed.
    pub(super) fn pivot(&self) -> Vec3 {
        let joint = || Some(self.studio.handles()[self.selected()?].position);
        let held = self.studio.held_middle().or_else(joint);
        let [width, height] = self.sheet.size.map(|side| side as f32);
        let shows = |at: &Vec3| {
            let [x, y] = self.camera.locate(*at);
            let is_ahead = (*at - self.camera.eye()).dot(self.camera.axes()[2]) > 0.0;
            is_ahead && x.abs() < 0.5 * width / height && y.abs() < 0.5
        };
        held.filter(shows)
            .unwrap_or_else(|| self.studio.framed_middle(&self.camera))
    }

    /// Turns the view, given how far the drag went in all, in points.
    pub(super) fn steer(&mut self, by: [f32; 2]) {
        let snaps = self.modifiers.shift_key();
        let Some(turn) = &mut self.turn else {
            return;
        };
        let to = turn.drag(by, snaps);
        if to != self.camera {
            self.looks.mark(turn.from());
        }
        self.camera = to;
    }

    pub(super) fn spin(&mut self, spin: Spin) {
        match spin {
            Spin::Start(axis, pace) => {
                self.gliding = None;
                self.turn = Some(Turn::new(self.camera, self.pivot(), pace, Some(axis)));
            }
            Spin::By(by) => self.steer(by),
            Spin::End => self.turn = None,
        }
    }

    pub(super) fn face(&mut self, face: Face) {
        let around = self.pivot();
        let to = face.seen_from(&self.camera, around);
        self.glide_to(to, Some(around));
    }

    /// All of the creature from the side that the view is on.
    pub(super) fn whole(&self) -> OrbitCamera {
        let (middle, radius) = self.studio.flesh().bounding_sphere();
        OrbitCamera {
            target: middle,
            distance: 1.1 * radius / OrbitCamera::HALF_HEIGHT,
            ..self.camera
        }
    }

    pub(super) fn is_close(&self) -> bool {
        self.camera.distance < 0.5 * self.whole().distance
    }

    pub(super) fn step(&mut self) {
        if self.is_close() {
            self.spot = Some(self.camera);
            let whole = self.whole();
            // The first view sits a little closer, because creatures rarely fill their sphere.
            let distance = 0.8 * whole.distance;
            let whole = self.framed(OrbitCamera { distance, ..whole });
            self.glide_to(whole, None);
        } else if let Some(spot) = self.spot.take() {
            self.glide_to(spot, None);
        }
    }

    pub(super) fn go_to(&mut self, [x, y]: [f32; 2]) {
        let whole = self.whole();
        let skin = self.studio.flesh();
        let Some(target) = skin.raycast(whole.eye(), whole.ray(x, y)) else {
            return;
        };
        let distance = self.camera.distance.min(0.3 * whole.distance);
        let to = OrbitCamera {
            target,
            distance,
            ..self.camera
        };
        self.glide_to(to, None);
    }

    pub(super) fn look_back(&mut self) {
        self.gliding = None;
        if let Some(to) = self.looks.back(&self.camera) {
            self.gliding = Some((Glide::new(self.camera, to, None), self.now()));
        }
    }

    pub(super) fn glide_to(&mut self, to: OrbitCamera, around: Option<Vec3>) {
        if to != self.camera {
            self.looks.mark(self.camera);
            self.gliding = Some((Glide::new(self.camera, to, around), self.now()));
        }
    }

    /// Follows the view to where it is going by itself.
    pub(super) fn glide(&mut self, now: Instant) {
        if let Some((glide, since)) = &self.gliding {
            let time = now.saturating_duration_since(*since).as_secs_f32() / GLIDE_SECONDS;
            self.camera = glide.at(time);
            if time >= 1.0 {
                self.gliding = None;
            }
        }
    }

    pub(super) fn show_ground(&mut self, shows: bool) {
        self.shows_ground = shows;
        if !self.travel.is_replay {
            self.prefs.keep(&self.choices_now());
        }
    }

    pub(super) fn show_help(&mut self, shows: bool) {
        self.shows_help = shows;
        if !self.travel.is_replay {
            self.prefs.keep(&self.choices_now());
        }
    }

    pub(super) fn light(&self) -> Light {
        let follows = || Light::following(&self.camera);
        self.parked.unwrap_or_else(follows)
    }

    pub(super) fn park_light(&mut self, parks: bool) {
        self.parked = parks.then(|| self.light());
        self.say(match parks {
            true => {
                let [moves, frees] = ["move-the-light", "park-the-light"]
                    .map(|id| commands::light_key(&self.keymap, id));
                match (moves, frees) {
                    (Some(moves), Some(frees)) => format!(
                        "The light stays here. {moves} and the mouse move it, and {frees} lets \
                         it follow you again."
                    ),
                    _ => "The light stays here.".to_owned(),
                }
            }
            false => "The light follows you again.".to_owned(),
        });
    }

    pub(super) fn start_aim(&mut self) {
        if self.aim.is_some() {
            return;
        }
        self.aim = Some(Aim {
            from: self.light(),
            start: self.cursor,
            before: self.parked,
            around: self.studio.framed_middle(&self.camera),
            is_held: self.pressed_keys.control_key() || self.pressed_keys.super_key(),
        });
        self.parked = Some(self.light());
    }

    pub(super) fn pull_light(&mut self) {
        if let Some(aim) = &self.aim {
            let height = f64::from(self.sheet.size[1]);
            let by = [self.cursor.x - aim.start.x, aim.start.y - self.cursor.y];
            let [around, up] = by.map(|way| (way / height) as f32 * LIGHT_TURN);
            self.parked = Some(aim.from.swung(around, up));
            self.redraw();
        }
    }

    /// Leaves the light where it is now.
    pub(super) fn finish_aim(&mut self) {
        if let Some(aim) = self.aim.take() {
            if aim.before.is_none() {
                let text = "The light stays here. Press `L` to let it follow you again.";
                self.say(self.keymap.tell(text));
            }
            self.redraw();
        }
    }

    /// The light on a globe around the creature, while it is being moved.
    pub(super) fn sun(&self, on_window: impl Fn([f32; 2]) -> [f32; 2]) -> Option<Sun> {
        const RADIUS: f32 = 0.24;
        let aim = self.aim.as_ref()?;
        let [right, up, forward] = self.camera.axes();
        let lamp = self.light().lamp;
        let [x, y] = self.camera.locate(aim.around);
        let at = [x + RADIUS * lamp.dot(right), y + RADIUS * lamp.dot(up)];
        Some(Sun {
            middle: on_window([x, y]),
            radius: RADIUS * self.sheet.size[1] as f32,
            at: on_window(at),
            is_behind: lamp.dot(forward) > 0.0,
        })
    }

    /// The axes that the view turns around, in the scene.
    pub(super) fn spindle(&self, pixels: impl Fn(&Vec3) -> [f32; 2]) -> Option<Spindle> {
        let turn = self.turn.as_ref()?;
        let [right, _, forward] = self.camera.axes();
        let long = 0.2 * (turn.around - self.camera.eye()).dot(forward);
        let axes = match turn.axis? {
            Axis::Around => vec![Vec3::Y],
            Axis::Tilt => vec![right],
            Axis::Both => vec![Vec3::Y, right],
        };
        let ends = |axis: Vec3| [-long, long].map(|far| pixels(&(turn.around + axis * far)));
        Some(Spindle {
            around: pixels(&turn.around),
            axes: axes.into_iter().map(ends).collect(),
        })
    }
}
