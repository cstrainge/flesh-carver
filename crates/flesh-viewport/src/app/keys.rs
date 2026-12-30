//! What the keys, the wheel and dropped files do.

use super::*;

impl App {
    /// The few shortcuts that also work while a name is being typed. All others are for the
    /// text.
    pub(super) fn key_while_typing(&mut self, key: &Key) {
        let held = self.pressed_keys;
        // A key without Ctrl or Cmd is a letter of the text.
        let is_shortcut = Keys::pressed(key, held).has_command();
        if is_shortcut && commands::opens_search(&self.keymap, key, held) {
            self.searches = !self.searches;
            return self.redraw();
        }
        match commands::always(&self.keymap, key, held) {
            Some(Always::SaveAs) => self.finish_typing(AfterTyping::SaveAs),
            Some(Always::Save) => self.finish_typing(AfterTyping::Save),
            Some(Always::Quit) => self.put_away(Next::Quit),
            None => return,
        }
        self.searches = false;
    }

    pub fn key(&mut self, key: Key) {
        if self.is_opening() && self.next.is_none() {
            let is_command = self.modifiers.control_key() || self.modifiers.super_key();
            match key {
                Key::Escape => self.leave_opening(),
                Key::Character(key) if key == "q" && is_command => self.quit(),
                _ => {}
            }
            return;
        }
        self.hear(|| Step::Key(key.clone()));
        self.follow_trail();
        // A key that was clicked is for the hand, and makes no shortcuts of the others.
        self.modifiers = self.hand(self.pressed_keys);
        self.press_key(key);
        self.modifiers = self.hand(self.pressed_keys).with(self.latched);
    }

    /// What the keys that are down mean to a drag.
    fn hand(&self, down: Modifiers) -> Modifiers {
        self.keymap.hand(down, self.travel.has_cmd)
    }

    fn press_key(&mut self, key: Key) {
        let held = self.pressed_keys;
        if self.is_typing {
            return self.key_while_typing(&key);
        }
        // Whatever is going on may be what sucks.
        if commands::marks(&self.keymap, &key, held) {
            return self.mark();
        }
        if let Some(aim) = &self.aim {
            if key == Key::Escape {
                self.parked = aim.before;
                self.aim = None;
                self.redraw();
            }
            return;
        }
        if let Some(hold) = commands::hold(&self.keymap, &key, held)
            && self.is_at_work()
        {
            if !self.holds.contains(&hold) {
                self.holds.push(hold);
                self.knob = None;
            }
            return self.redraw();
        }
        let is_growing = self.tool == Tool::Grow
            && self.was_making
            && matches!(self.drag, Some((_, Drag::Joint)));
        if self.next.is_some() {
            match key {
                Key::Enter => self.act(Action::Save),
                Key::Escape => self.act(Action::KeepWorking),
                _ => {}
            }
            return self.redraw();
        }
        if self.asks_to_export {
            match key {
                Key::Enter => self.act(Action::Export(true)),
                Key::Escape => self.act(Action::Export(false)),
                _ => {}
            }
            return self.redraw();
        }
        if self.asks_to_print {
            match key {
                Key::Enter => self.act(Action::Print(true)),
                Key::Escape => self.act(Action::Print(false)),
                _ => {}
            }
            return self.redraw();
        }
        if commands::always(&self.keymap, &key, held) == Some(Always::Quit) {
            self.put_away(Next::Quit);
            return self.redraw();
        }
        if self.asks_which() {
            match key {
                // Undo can still bring back what was here.
                Key::Enter => self.act(Action::TakeTheirs),
                Key::Escape => self.act(Action::DecideLater),
                _ => {}
            }
            return self.redraw();
        }
        if !self.crashed.is_empty() {
            match key {
                Key::Enter => self.recover(Answer::BringBack),
                Key::Escape => self.recover(Answer::Later),
                _ => {}
            }
            return self.redraw();
        }
        if key == Key::Escape && self.drag.is_none() && self.is_plugin_at_work() {
            return self.stop_plug();
        }
        if key == Key::Escape && self.drag.is_some() {
            self.put_back();
            return self.redraw();
        }
        let is_busy = self.drag.is_some() || self.tuning.is_some();
        if commands::opens_search(&self.keymap, &key, held) && !is_busy {
            self.searches = true;
            return self.redraw();
        }
        if key == Key::Escape && self.latched != Modifiers::default() && self.choices.is_none() {
            return self.latch(Modifiers::default());
        }
        if key == Key::Escape && self.has_help_open && self.choices.is_none() && self.drag.is_none()
        {
            self.has_help_open = false;
            return self.redraw();
        }
        if self.choices.is_some() && key == Key::Escape {
            self.act(Action::GoBack);
            return self.redraw();
        }
        if is_growing && commands::plants(&self.keymap, &key, held) {
            self.pull();
            self.studio.plant();
            self.grabbed_at = self.cursor;
        } else {
            let mut commands = commands::all(&self.desk()).into_iter();
            let Some(command) = commands.find(|it| it.answers_to(&self.keymap, &key, held)) else {
                return;
            };
            // The rest would pull the creature out from under the hand.
            let is_busy = self.drag.is_some() || self.tuning.is_some();
            if is_busy && !command.works_in_hand() {
                return;
            }
            let was_aiming = self.aim.is_some();
            for action in command.run {
                self.act(action);
            }
            if let Some(aim) = self.aim.as_mut().filter(|_| !was_aiming) {
                aim.is_held = true;
            }
            self.sight = command.shows;
        }
        self.changed = true;
        self.redraw();
    }

    /// Whether a key does nothing more while it stays down. Otherwise the light would go on
    /// and off.
    pub fn ignores_repeats(&self, key: &Key) -> bool {
        self.is_for_light(key) || commands::hold(&self.keymap, key, Modifiers::default()).is_some()
    }

    fn is_for_light(&self, key: &Key) -> bool {
        let key = Keys::pressed(key, Modifiers::default());
        let mut keys = commands::light_keys(&self.keymap).into_iter();
        keys.any(|own| own.bare() == key)
    }

    /// Something that a key brings in sight, which only the window can do.
    pub fn take_sight(&mut self) -> Option<Sight> {
        self.sight.take()
    }

    /// Whether the artist gave this key to anything.
    pub fn has_own_key(&self, key: &Key, held: Modifiers) -> bool {
        self.keymap.is_taken("", &Keys::pressed(key, held))
    }

    /// Whether nothing on the screen waits for an answer.
    pub(super) fn is_at_work(&self) -> bool {
        let asks = self.asks_to_export || self.asks_to_print || self.asks_which();
        !asks && self.next.is_none() && self.crashed.is_empty() && self.choices.is_none()
    }

    /// A key that is no longer down.
    pub fn key_up(&mut self, key: &Key) {
        self.hear(|| Step::KeyUp(key.clone()));
        if self.is_for_light(key) {
            self.let_light_go();
        }
        if let Some(hold) = commands::hold(&self.keymap, key, Modifiers::default()) {
            self.holds.retain(|held| *held != hold);
            self.redraw();
        }
    }

    /// The window no longer hears of keys that are let go.
    pub fn look_away(&mut self) {
        self.hear(|| Step::LookAway);
        self.let_light_go();
        self.holds.clear();
    }

    /// Ends moving the light if that goes on for as long as the keys are held.
    pub(super) fn let_light_go(&mut self) {
        if self.aim.as_ref().is_some_and(|aim| aim.is_held) {
            self.finish_aim();
        }
    }

    pub(super) fn deselect(&mut self) {
        if self.studio.sets_limits() {
            return self.studio.set_sets_limits(false);
        }
        self.pause();
        if self.studio.has_stroke() {
            self.studio.drop_stroke();
        } else {
            self.picks_strokes = self.tool == Tool::Vein;
        }
        self.select(None);
        self.studio.finish_expression();
        self.studio.deselect();
        self.studio.drop_line();
    }

    /// Whether a drag slices something off, wherever it starts.
    pub(super) fn trims(&self) -> bool {
        self.tool == Tool::Sculpt
            && !self.picks_strokes
            && !self.modifiers.shift_key()
            && self.studio.brushes().picked == Brush::Trim
    }

    /// The line that is being drawn, and the side that it slices off.
    pub(super) fn trim_line(&self) -> Option<[[f32; 2]; 3]> {
        if !matches!(self.drag, Some((_, Drag::Trim))) || !self.is_dragged {
            return None;
        }
        let ends = [self.grabbed_at, self.cursor];
        let rays = ends.map(|at| self.ray(at));
        let out = self.studio.trim_side(&self.camera, rays, self.digs())?;
        let [right, up, _] = self.camera.axes();
        let way = [out.dot(right), -out.dot(up)];
        let long = way[0].hypot(way[1]).max(1e-6);
        let [a, b] = ends.map(|at| [at.x as f32, at.y as f32]);
        Some([a, b, way.map(|x| x / long)])
    }

    /// Whether a brush takes away instead of adding.
    pub(super) fn digs(&self) -> bool {
        self.modifiers.alt_key() || self.pen.is_some_and(|pen| pen.is_eraser)
    }

    /// How strong a brush is because of how hard the pen presses, from 0 to 1. A hand that
    /// draws at ease presses far less than it can, and should still leave a clear mark.
    pub(super) fn firmness(&self) -> f32 {
        let pressure = self.pen.and_then(|pen| pen.pressure);
        pressure.map_or(1.0, |pressure| pressure.clamp(0.0, 1.0).powf(0.6))
    }

    /// What the pen does as of now, or `None` for a mouse and for a pen in the air. Say so
    /// before the press or the move that came with it.
    pub fn set_pen(&mut self, pen: Option<Pen>) {
        if pen != self.pen {
            self.hear(|| Step::Pen(pen));
        }
        if !self.has_pen && pen.is_some_and(|pen| pen.pressure.is_some()) {
            self.has_pen = true;
            self.redraw();
        }
        self.pen = pen;
    }

    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        if modifiers != self.pressed_keys {
            self.hear(|| Step::Held(modifiers));
            self.pressed_keys = modifiers;
            self.modifiers = self.hand(modifiers).with(self.latched);
            // The pointer tells what a drag would do now.
            self.redraw();
        }
        let needs_command = || {
            let keys = commands::light_keys(&self.keymap);
            keys.first().is_some_and(Keys::has_command)
        };
        if !modifiers.control_key() && !modifiers.super_key() && needs_command() {
            self.let_light_go();
        }
    }

    /// Holds these keys without a finger on them.
    pub(super) fn latch(&mut self, keys: Modifiers) {
        self.latched = keys;
        self.modifiers = self.hand(self.pressed_keys).with(keys);
        self.redraw();
    }

    /// The wheel, sideways and up.
    pub fn wheel(&mut self, [x, y]: [f32; 2]) {
        self.hear(|| Step::Wheel([x, y]));
        self.follow_trail();
        if self.is_over_panel() {
            return;
        }
        if self.has_command()
            && (self.paints() || matches!(self.tool, Tool::Sculpt | Tool::Scar | Tool::Hair))
        {
            // Some systems turn the wheel sideways while Shift is down.
            self.tune_brush(if y == 0.0 { x } else { y });
        } else {
            self.scroll(y);
        }
    }

    /// Two fingers that move apart.
    pub fn pinch(&mut self, amount: f32) {
        self.hear(|| Step::Pinch(amount));
        self.follow_trail();
        if !self.is_over_panel() {
            self.zoom(amount);
        }
    }

    /// A file that was dropped on the window.
    pub fn drop_file(&mut self, path: PathBuf) {
        self.hear(|| {
            let name = path.file_name().unwrap_or_default();
            Step::Dropped(name.to_string_lossy().into_owned())
        });
        if self.drag.is_none() {
            self.put_away(Next::Open(path));
        }
    }

    /// Closes the window, or asks about unsaved work first.
    pub fn quit(&mut self) {
        self.hear(|| Step::Closing);
        self.put_away(Next::Quit);
    }

    /// Goes on with what came back from outside the window.
    pub fn pick_up(&mut self, picked: Picked) {
        if let Picked::Drawn(pictures) = picked {
            for (path, picture) in pictures {
                for prefab in &mut self.prefabs {
                    if prefab.drawn_from.as_ref() == Some(&path) {
                        prefab.picture = match picture.clone() {
                            Picture::Broken(problem) => {
                                prefab.problem = Some(problem);
                                Picture::Missing
                            }
                            picture => picture,
                        };
                    }
                }
            }
            self.is_drawing = false;
            return self.redraw();
        }
        let picked = match picked {
            Picked::Made(made) => return self.take_made(made),
            picked => picked,
        };
        self.hear_picked(&picked);
        match picked {
            Picked::Drawn(..) | Picked::Made(_) => {}
            Picked::Open(path) => self.put_away(Next::Open(path)),
            Picked::SaveAs(path) => self.save_as(path),
            Picked::Export { path, order } => self.export(path, order),
            Picked::Print { path, print } => self.print(path, print),
            Picked::Project(path) => self.pick_project(&path),
            Picked::Engine(kind, path) => self.pick_engine(kind, &path),
            Picked::NewProject(kind, path) => self.make_project(kind, &path),
            Picked::Piece(path) => self.keep_piece(&path),
            Picked::Body(path) => self.keep_body(&path),
            Picked::Exported(told) => self.say_result(told),
            Picked::PrefsTo { path, is_whole } => self.export_prefs(&path, is_whole),
            Picked::PrefsFrom(path) => self.read_prefs(&path),
            Picked::Touched => self.check_file(),
            #[cfg(target_os = "macos")]
            Picked::Quit => self.put_away(Next::Quit),
        }
    }
}
