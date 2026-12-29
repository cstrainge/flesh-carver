//! An experiment: commands and tools of plugins, run a little for each image so that nothing
//! they do holds up the window.

use serde_json::json;

use super::*;
use crate::plugged::{Plugged, Plugs, Transaction};

/// The most time that plugins get of an image.
const SHARE: Duration = Duration::from_millis(4);

#[derive(Default)]
pub(super) struct Plugins {
    runs: Option<Box<dyn Plugs>>,
    pub list: Vec<Plugged>,
    /// The command whose panel is open, or the tool in hand.
    pub open: Option<String>,
    at_work: Option<Work>,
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
        let (is_tool, is_bare) = (plugged.is_tool, plugged.dials.is_empty());
        if is_tool {
            // Only this one tool of the experiment, which works on the same layers.
            self.pick(Tool::Fat);
        }
        self.plugins.open = Some(id.clone());
        if is_bare && !is_tool {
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
        self.plugins.at_work = Some(Work {
            id,
            label,
            transaction: self.studio.start_transaction(),
            is_free: false,
            is_last,
            heard: self.cursor,
        });
        self.redraw();
        true
    }

    fn pointer_for_plug(&self) -> serde_json::Value {
        let [_, _, facing] = self.camera.axes();
        json!({ "eye": self.camera.eye(), "ray": self.ray(self.cursor), "facing": facing })
    }

    /// Whether the tool in hand comes from a plugin.
    pub(super) fn plug_in_hand(&self) -> Option<&Plugged> {
        let open = self.plugins.open.as_ref()?;
        let mut tools = self.plugins.list.iter().filter(|p| p.is_tool);
        tools
            .find(|p| p.id == *open)
            .filter(|_| self.tool == Tool::Fat)
    }

    pub(super) fn press_plug(&mut self) -> bool {
        let Some(tool) = self.plug_in_hand() else {
            return false;
        };
        let id = tool.id.clone();
        let own = id.split_once('.').map_or("", |(_, own)| own);
        let what = json!({
            "is": "press",
            "tool": own,
            "pointer": self.pointer_for_plug(),
            "inputs": tool.inputs(),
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
        let until = Instant::now() + SHARE;
        loop {
            let pointer = self.pointer_for_plug();
            let (Some(work), Some(runs)) = (&mut self.plugins.at_work, &mut self.plugins.runs)
            else {
                return;
            };
            if work.is_free {
                let is_dragging = matches!(self.drag, Some((_, Drag::Plug)));
                if is_dragging && !self.is_dragged || work.heard == self.cursor {
                    if work.is_last {
                        self.end_plug(Ok(()));
                    }
                    return;
                }
                let what = json!({ "is": "move", "pointer": pointer });
                if let Err(why) = runs.tell(&work.id, &what) {
                    return self.end_plug(Err(why));
                }
                (work.is_free, work.heard) = (false, self.cursor);
            }
            let left = until.saturating_duration_since(Instant::now());
            let went = runs.go_on(&work.id, &mut self.studio, left);
            let says = runs.progress(&work.id);
            self.changed = true;
            match went {
                Some(Ok(())) => {
                    work.is_free = true;
                    if work.is_last && work.heard == self.cursor {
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
        self.studio.end_transaction(work.transaction, went.is_ok());
        self.changed = true;
        self.message = None;
        if let Err(why) = went {
            let why = why.lines().next().unwrap_or_default();
            let why = why.strip_prefix("Error: ").unwrap_or(why);
            self.say(format!("{}: {why} The creature is as it was.", work.label));
        }
        self.redraw();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::{app::tests::table, commands, plugged::PlugDial};

    /// Makes it plumper in five steps, and then does what it is asked to.
    struct Fake {
        steps: usize,
        ends: Option<Result<(), String>>,
    }

    impl Plugs for Fake {
        fn list(&self) -> Vec<Plugged> {
            vec![Plugged {
                id: "fake.swell".into(),
                label: "Swell up".into(),
                more: "Makes it plumper".into(),
                words: "balloon".into(),
                from: "Fake 1.0.0, Standard extensions".into(),
                is_tool: false,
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
            studio: &mut Studio,
            _: Duration,
        ) -> Option<Result<(), String>> {
            if self.steps == 5 {
                return self.ends.clone();
            }
            self.steps += 1;
            let to = 0.1 * self.steps as f32;
            Some(
                studio
                    .answer_plugin(&json!({ "op": "setFat", "to": to }))
                    .map(|_| ()),
            )
            .filter(|went| went.is_err())
        }

        fn progress(&self, _: &str) -> Option<String> {
            None
        }

        fn stop(&mut self, _: &str) {}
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
        for asked in ["swell", "balloon"] {
            let found = commands::find(&all, asked, &[]);
            let first = found.first().expect("something");
            assert_eq!(first.label, "Swell up");
            assert!(first.more.contains("Standard extensions"), "{}", first.more);
        }
    }
}
