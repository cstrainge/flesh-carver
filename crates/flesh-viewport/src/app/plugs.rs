//! Commands and tools of plugins, run a little for each image so that nothing
//! they do holds up the window.

use serde_json::json;

use super::{pressing::TOO_HARD, *};
use crate::plugged::{On, Plugged, Plugs, Transaction};

/// The most time that plugins get of an image.
const SHARE: Duration = Duration::from_millis(4);

#[derive(Default)]
pub(super) struct Plugins {
    runs: Option<Box<dyn Plugs>>,
    pub list: Vec<Plugged>,
    /// The command whose panel is open, or the tool in hand.
    pub open: Option<String>,
    at_work: Option<Work>,
    /// What the one at work was told about, by number.
    met: Vec<Meeting>,
    /// Each with the pointer as it was on it.
    found: Vec<(Target, Point)>,
}

struct Work {
    id: String,
    label: String,
    transaction: Transaction,
    /// Whether it has done all that it was told.
    is_free: bool,
    /// Whether nothing more comes, so that it is over once it is free.
    is_last: bool,
    /// Where the pointer was when it heard of it last.
    heard: Point,
    /// Whether it draws, and the way of the pointer that it has not heard of yet.
    draws: bool,
    way: Vec<(Point, f32)>,
    /// Whether it still has to hear that the drag is over.
    hears_end: bool,
}

impl App {
    /// Gives the app its plugins.
    pub fn plug_in(&mut self, runs: Box<dyn Plugs>) {
        self.plugins.list = runs.list();
        self.plugins.runs = Some(runs);
    }

    pub fn is_plugin_at_work(&self) -> bool {
        self.plugins.at_work.is_some()
    }

    /// Whether this has to wait until the plugin at work is done. Looking around does not.
    pub(super) fn waits_for_plugin(&mut self, action: Option<&Action>) -> bool {
        let looks = |action: &Action| {
            matches!(
                action,
                Action::ShowBones(_)
                    | Action::BoneStrength(_)
                    | Action::ShowGround(_)
                    | Action::ShowHelp(_)
                    | Action::OpenHelp(_)
                    | Action::Search(_)
                    | Action::ResetView
                    | Action::Face(_)
                    | Action::Spin(_)
                    | Action::LookBack
                    | Action::StopPlug
            )
        };
        let Some(work) = &self.plugins.at_work else {
            return false;
        };
        if action.is_some_and(looks) {
            return false;
        }
        let label = work.label.clone();
        self.say(format!("{label} is still at it. Escape stops it."));
        true
    }

    /// Opens the panel of a command, takes a tool in hand, or runs what needs no panel.
    pub(super) fn pick_plug(&mut self, id: String) {
        let Some(plugged) = self.plugins.list.iter().find(|p| p.id == id) else {
            return self.say("That plugin is not there.");
        };
        if let Some(tool) = plugged.tool {
            return self.pick(Tool::Plug(tool));
        }
        let is_bare = plugged.dials.is_empty();
        self.plugins.open = Some(id.clone());
        if is_bare {
            self.run_plug(id);
        }
    }

    pub(super) fn turn_plug_dial(&mut self, id: &str, name: &str, value: f32) {
        let plugged = self.plugins.list.iter_mut().find(|p| p.id == id);
        let dials = plugged.into_iter().flat_map(|p| p.dials.iter_mut());
        for dial in dials.filter(|dial| dial.id == name) {
            dial.value = value;
        }
    }

    pub(super) fn run_plug(&mut self, id: String) {
        let Some(plugged) = self.plugins.list.iter().find(|p| p.id == id) else {
            return;
        };
        let command = id.split_once('.').map_or("", |(_, own)| own);
        let what = json!({ "is": "run", "command": command, "inputs": plugged.inputs() });
        self.set_to_work(id, &what, true);
    }

    fn set_to_work(&mut self, id: String, what: &serde_json::Value, is_last: bool) -> bool {
        let label = self.plugins.list.iter().find(|p| p.id == id);
        let label = label.map_or(String::new(), |p| p.label.clone());
        let Some(runs) = &mut self.plugins.runs else {
            return false;
        };
        if let Err(why) = runs.tell(&id, what) {
            self.say(format!("{label} did not start: {why}"));
            return false;
        }
        let at_work = id.clone();
        self.plugins.met.clear();
        self.plugins.found.clear();
        self.plugins.at_work = Some(Work {
            id,
            label,
            transaction: self.studio.start_transaction(),
            is_free: false,
            is_last,
            heard: self.cursor,
            draws: self.plugins.list.iter().any(|p| p.id == at_work && p.draws),
            way: Vec::new(),
            hears_end: !is_last,
        });
        self.redraw();
        true
    }

    /// Whether the plugin at work gets all of the way that the pointer takes.
    pub(super) fn plug_draws(&self) -> bool {
        self.plugins.at_work.as_ref().is_some_and(|work| work.draws)
    }

    /// Keeps the way of the pointer until the plugin has time for it.
    pub(super) fn lead_plug(&mut self, way: Vec<(Point, f32)>) {
        if let Some(work) = &mut self.plugins.at_work {
            work.way.extend(way);
        }
    }

    fn pointer_for_plug(&self, way: &[(Point, f32)]) -> serde_json::Value {
        let [_, _, facing] = self.camera.axes();
        let one = |at: Point, press: f32| json!({ "ray": self.ray(at), "at": [at.x, at.y], "press": press });
        let mut pointer = one(self.cursor, self.pressed);
        pointer["eye"] = json!(self.camera.eye());
        pointer["facing"] = json!(facing);
        pointer["way"] = way.iter().map(|(at, press)| one(*at, *press)).collect();
        pointer
    }

    /// Whether the tool in hand comes from a plugin.
    pub(super) fn plug_in_hand(&self) -> Option<&Plugged> {
        if self.tool == Tool::Fat && self.studio.stuffs() {
            // Guts are not in there.
            return None;
        }
        if self.tool == Tool::Sculpt {
            if self.picks_strokes {
                return None;
            }
            let (deed, cuts) = self.sculpts_with();
            let does = |one: &&Plugged| one.brushes.contains(&deed.brush) && !cuts;
            let mut all = self.plugins.list.iter();
            return all.find(|one| one.drives == Some(Tool::Sculpt) && does(one));
        }
        let is_it = |one: &&Plugged| match self.tool {
            Tool::Plug(tool) => one.tool == Some(tool),
            tool => one.drives == Some(tool),
        };
        self.plugins.list.iter().find(is_it)
    }

    /// What a press would sculpt with, and whether it would cut the skin open.
    fn sculpts_with(&self) -> (Deed, bool) {
        let smooths = self.modifiers.shift_key();
        self.studio.sculpts_with(smooths, self.digs())
    }

    /// Starts the plugin of the tool in hand, if it has one, before anybody needs it.
    pub(super) fn warm_plug(&mut self) {
        let id = self.plug_in_hand().map(|plugged| plugged.id.clone());
        if let (Some(id), Some(runs)) = (id, &mut self.plugins.runs) {
            runs.warm(&id);
        }
    }

    pub(super) fn press_plug(&mut self) -> bool {
        let Some(tool) = self.plug_in_hand() else {
            return false;
        };
        let has_hold = match tool.on {
            On::Skin => self.is_on_skin(),
            On::Meeting => self.meeting_under_cursor().is_some(),
            On::Part => self.part_to_cut().is_some(),
        };
        if !has_hold {
            return false;
        }
        let mut inputs = tool.inputs();
        if tool.drives == Some(Tool::Fat) {
            inputs["spot"] = json!(self.studio.fattens_spot());
        }
        if tool.drives == Some(Tool::Sculpt) {
            let (deed, _) = self.sculpts_with();
            let brushes = self.studio.brushes();
            inputs["brush"] = json!(deed.brush);
            inputs["width"] = json!(self.studio.sculpt_width());
            inputs["strength"] = json!(self.studio.strength_of(deed));
            inputs["tapers"] = json!(brushes.tapers);
        }
        let (id, draws) = (tool.id.clone(), tool.draws);
        if draws {
            self.pressed = self.firmness();
        }
        let own = id.split_once('.').map_or("", |(_, own)| own);
        let what = json!({
            "is": "press",
            "tool": own,
            "pointer": self.pointer_for_plug(&[]),
            "inputs": inputs,
        });
        self.set_to_work(id, &what, false)
    }

    /// No more moves come. It may still have to work on the last one.
    pub(super) fn release_plug(&mut self) {
        if let Some(work) = &mut self.plugins.at_work {
            work.is_last = true;
        }
    }

    /// Lets the plugin at work go on, for the next image.
    pub(super) fn tend_plugs(&mut self) {
        if self.plugins.at_work.is_none() {
            return;
        }
        let until = Instant::now() + SHARE;
        loop {
            let way = self
                .plugins
                .at_work
                .as_mut()
                .map(|work| std::mem::take(&mut work.way));
            let way = way.unwrap_or_default();
            let pointer = self.pointer_for_plug(&way);
            let (Some(work), Some(runs)) = (&mut self.plugins.at_work, &mut self.plugins.runs)
            else {
                return;
            };
            if !work.is_free {
                work.way = way;
            } else {
                let is_dragging = matches!(self.drag, Some((_, Drag::Plug)));
                let is_over = match work.draws {
                    true => way.is_empty(),
                    false => is_dragging && !self.is_dragged || work.heard == self.cursor,
                };
                if is_over && !work.is_last {
                    return;
                }
                if is_over && !work.hears_end {
                    return self.end_plug(Ok(()));
                }
                let what = match is_over {
                    true => json!({ "is": "release" }),
                    false => json!({ "is": "move", "pointer": pointer }),
                };
                work.hears_end &= !is_over;
                if let Err(why) = runs.tell(&work.id, &what) {
                    return self.end_plug(Err(why));
                }
                (work.is_free, work.heard) = (false, self.cursor);
            }
            let left = until.saturating_duration_since(Instant::now());
            let id = work.id.clone();
            let Some(mut runs) = self.plugins.runs.take() else {
                return;
            };
            let went = runs.go_on(&id, left, &mut |ask| self.answer_plug(ask));
            let says = runs.progress(&id);
            self.plugins.runs = Some(runs);
            self.changed = true;
            let Some(work) = &mut self.plugins.at_work else {
                return;
            };
            match went {
                Some(Ok(())) => {
                    work.is_free = true;
                    if work.is_last && !work.hears_end {
                        return self.end_plug(Ok(()));
                    }
                    if !work.is_last {
                        self.redraw();
                    }
                }
                Some(Err(why)) => return self.end_plug(Err(why)),
                None => {
                    let label = work.label.clone();
                    if let Some(says) = says {
                        self.say(format!("{label}: {says}. Escape stops it."));
                    }
                    return self.redraw();
                }
            }
        }
    }

    /// Does what a plugin asks. What is about the picture and the pointer is in here, and the
    /// rest in [`Studio::answer_plugin`].
    fn answer_plug(&mut self, ask: &serde_json::Value) -> Result<serde_json::Value, String> {
        let gone = "That is not there any more.";
        let id = ask["id"].as_u64().unwrap_or(u64::MAX) as usize;
        match ask["op"].as_str() {
            Some("stroke") => {
                let went = self.studio.answer_plugin(ask);
                if went.as_ref().is_ok_and(|went| *went == json!(false)) {
                    self.say(TOO_HARD);
                }
                went
            }
            Some("meeting") => {
                let meeting = self.with_pointer(ask, |app| app.meeting_under_cursor());
                Ok(meeting.map_or(json!(null), |meeting| {
                    self.plugins.met.push(meeting);
                    let id = self.plugins.met.len() - 1;
                    json!({ "id": id, "isFused": self.plugins.met[id].is_fused })
                }))
            }
            Some("fuse") => {
                let meeting = self.plugins.met.get(id).ok_or(gone)?;
                let is_same = ask["fuses"] == json!(meeting.is_fused);
                let meeting = meeting.clone();
                Ok(json!(is_same || self.studio.toggle_fuse(&meeting)))
            }
            Some("under") => {
                let kind = ask["kind"].as_str().unwrap_or_default().to_owned();
                let part = self.with_pointer(ask, |app| {
                    app.part_under_cursor(&kind).map(|part| (part, app.cursor))
                });
                Ok(part.map_or(json!(null), |part| {
                    self.plugins.found.push(part);
                    json!({ "id": self.plugins.found.len() - 1, "kind": kind })
                }))
            }
            Some("remove") => {
                let (part, at) = self.plugins.found.get(id).ok_or(gone)?.clone();
                let now = std::mem::replace(&mut self.cursor, at);
                let why_not = self.take_off(part);
                self.cursor = now;
                match why_not {
                    Some(why_not) => Err(why_not.to_owned()),
                    None => Ok(json!(null)),
                }
            }
            _ => self.studio.answer_plugin(ask),
        }
    }

    /// The pointer may have gone on since, so this looks where it was then.
    fn with_pointer<T>(&mut self, ask: &serde_json::Value, does: impl FnOnce(&mut Self) -> T) -> T {
        let now = self.cursor;
        if let [Some(x), Some(y)] = [0, 1].map(|i| ask["pointer"][i].as_f64()) {
            self.cursor = Point::new(x as _, y as _);
        }
        let result = does(self);
        self.cursor = now;
        result
    }

    /// Stops the plugin at work, and takes back all that it did.
    pub(super) fn stop_plug(&mut self) {
        let (Some(work), Some(runs)) = (self.plugins.at_work.take(), &mut self.plugins.runs) else {
            return;
        };
        runs.stop(&work.id);
        self.studio.end_transaction(work.transaction, false);
        self.changed = true;
        self.say(format!(
            "Stopped {}. The creature is as it was.",
            work.label
        ));
    }

    fn end_plug(&mut self, went: Result<(), String>) {
        let Some(work) = self.plugins.at_work.take() else {
            return;
        };
        let before = self.studio.place();
        let has_done = before != work.transaction.place();
        self.studio.end_transaction(work.transaction, went.is_ok());
        self.changed = true;
        self.message = None;
        if let Err(why) = went {
            let why = why.lines().next().unwrap_or_default();
            let why = why.strip_prefix("Error: ").unwrap_or(why);
            if has_done {
                self.say(format!("{}: {why} The creature is as it was.", work.label));
            } else {
                self.say(why.to_owned());
            }
        }
        self.redraw();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::{
        app::tests::table,
        commands,
        plugged::{Answer, PlugDial},
    };

    /// Makes it plumper in five steps, and then does what it is asked to.
    struct Fake {
        steps: usize,
        ends: Option<Result<(), String>>,
    }

    impl Plugs for Fake {
        fn list(&self) -> Vec<Plugged> {
            vec![Plugged {
                id: "fake.swell".into(),
                label: "Puff up".into(),
                more: "Makes it plumper".into(),
                words: "zeppelin".into(),
                from: "Fake 1.0.0, Standard extensions".into(),
                tool: None,
                drives: None,
                on: On::Skin,
                draws: false,
                brushes: Vec::new(),
                dials: vec![PlugDial {
                    id: "by".into(),
                    label: "How much".into(),
                    more: String::new(),
                    range: [0.0, 1.0],
                    value: 0.5,
                    is_switch: false,
                }],
            }]
        }

        fn tell(&mut self, _: &str, _: &Value) -> Result<(), String> {
            self.steps = 0;
            Ok(())
        }

        fn go_on(
            &mut self,
            _: &str,
            _: Duration,
            answer: Answer<'_>,
        ) -> Option<Result<(), String>> {
            if self.steps == 5 {
                return self.ends.clone();
            }
            self.steps += 1;
            let to = 0.1 * self.steps as f32;
            Some(answer(&json!({ "op": "setFat", "to": to })).map(|_| ()))
                .filter(|went| went.is_err())
        }

        fn progress(&self, _: &str) -> Option<String> {
            None
        }

        fn stop(&mut self, _: &str) {}

        fn warm(&mut self, _: &str) {}
    }

    fn app(ends: Option<Result<(), String>>) -> App {
        let mut app = table();
        app.plug_in(Box::new(Fake { steps: 0, ends }));
        app
    }

    fn run(app: &mut App, images: usize) {
        app.act(Action::RunPlug("fake.swell".into()));
        for _ in 0..images {
            app.go_on_to(Instant::now());
        }
    }

    #[test]
    fn a_run_is_one_step_to_undo_and_redo() {
        let mut app = app(Some(Ok(())));
        run(&mut app, 8);
        assert!(!app.is_plugin_at_work());
        assert!((app.studio.fat() - 0.5).abs() < 1e-4);
        app.act(Action::Undo);
        assert_eq!(app.studio.fat(), 0.0);
        assert!(!app.studio.can_undo());
        app.act(Action::Redo);
        assert!((app.studio.fat() - 0.5).abs() < 1e-4);
    }

    #[test]
    fn a_run_that_fails_leaves_the_creature_and_the_redo_as_they_were() {
        let mut app = app(Some(Err("Error: oh no".into())));
        app.studio.set_fat(-0.4);
        app.studio.drop_joint();
        app.act(Action::Undo);
        assert_eq!(app.studio.fat(), 0.0);
        run(&mut app, 8);
        assert_eq!(app.studio.fat(), 0.0);
        app.act(Action::Redo);
        assert!((app.studio.fat() + 0.4).abs() < 1e-4);
    }

    #[test]
    fn nothing_else_changes_the_creature_meanwhile_and_escape_takes_it_back() {
        let mut app = app(None);
        run(&mut app, 8);
        assert!(app.is_plugin_at_work());
        app.act(Action::Undo);
        assert!((app.studio.fat() - 0.5).abs() < 1e-4, "it waits");
        app.act(Action::Face(crate::look::Face::Left));
        app.key(Key::Escape);
        assert!(!app.is_plugin_at_work());
        assert_eq!(app.studio.fat(), 0.0);
        assert!(!app.studio.can_undo());
    }

    #[test]
    fn its_command_is_found_and_says_where_it_comes_from() {
        let app = app(None);
        let desk = app.desk();
        let all = commands::all(&desk);
        for asked in ["puff", "zeppelin"] {
            let found = crate::find::find(&all, asked, &[]);
            let first = found.first().expect("something");
            assert_eq!(first.command.label, "Puff up");
            assert!(
                first.command.more.contains("Standard extensions"),
                "{}",
                first.command.more
            );
        }
    }
}
