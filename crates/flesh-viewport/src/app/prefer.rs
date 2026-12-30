//! What the artist likes: changing it, undoing that, and taking it to another computer.

use super::*;
use crate::place::{Panels, Place};
use crate::prefs::{self, Choices, Folders, Preference};

/// How many changes can be undone.
const CHANGES: usize = 100;

/// The preferences before a change. The folders and panels are only there if it was about those
/// too.
pub(super) struct Before {
    choices: Choices,
    folders: Option<Folders>,
    panels: Option<Panels>,
}

impl App {
    pub(super) fn choices_now(&self) -> Choices {
        Choices {
            ground: self.shows_ground,
            hints: self.shows_help,
            bones: self.bone_strength,
            clay: self.clay,
            keymap: self.keymap.clone(),
        }
    }

    /// Everything that can have a key, with the ones that it has.
    pub fn entries(&self) -> Vec<commands::Entry> {
        commands::entries(&self.desk(), &self.keymap)
    }

    /// Whether there is a change of the preferences to undo.
    pub fn can_undo_preference(&self) -> bool {
        !self.before.is_empty()
    }

    /// A file with preferences that waits for a yes.
    pub fn import(&self) -> Option<&Import> {
        self.import.as_ref()
    }

    /// What this computer has that is on no other.
    pub fn folders(&self) -> Folders {
        self.prefs.folders()
    }

    /// Where the window was the last time.
    pub fn last_place(&self) -> Option<Place> {
        self.prefs.place()
    }

    /// Writes down where the window is, unless that is known.
    pub fn keep_place(&mut self, place: &Place) {
        if self.prefs.place().as_ref() != Some(place) {
            self.prefs.keep_place(place);
        }
    }

    /// Writes down which edit layer is in hand, for when this file is opened again.
    pub(super) fn keep_layer(&mut self) {
        if self.travel.is_replay {
            return;
        }
        if let Some(path) = &self.path {
            let layer = self.studio.layer_name();
            self.prefs.keep_layer(path, layer.as_deref());
        }
    }

    /// Takes the edit layer in hand that was in hand when this file was closed. A recording
    /// would not know about that.
    pub(super) fn take_up_layer(&mut self) {
        if self.is_on_trip() {
            return;
        }
        let layer = self.path.as_deref().and_then(|path| self.prefs.layer(path));
        if let Some(layer) = layer {
            self.studio.pick_layer(Some(&layer));
        }
    }

    /// What was open and folded in the window the last time.
    pub fn panels(&self) -> Panels {
        self.prefs.panels()
    }

    /// Whether other ones came with an import or with undo, and the window does not have them yet.
    pub fn take_panels(&mut self) -> bool {
        std::mem::take(&mut self.has_new_panels)
    }

    fn bring_panels(&mut self, panels: &Panels) {
        self.prefs.keep_panels(panels);
        self.has_new_panels = true;
    }

    pub fn keep_panels(&mut self, panels: Panels) {
        if self.prefs.panels() != panels {
            self.prefs.keep_panels(&panels);
        }
    }

    fn put_choices(&mut self, choices: Choices) {
        self.shows_ground = choices.ground;
        self.shows_help = choices.hints;
        self.bone_strength = choices.bones;
        self.clay = choices.clay;
        self.keymap = choices.keymap;
        self.modifiers = self
            .keymap
            .hand(self.pressed_keys, self.travel.has_cmd)
            .with(self.latched);
        self.holds.clear();
        if !self.travel.is_replay {
            let now = self.choices_now();
            self.prefs.keep(&now);
        }
        self.redraw();
    }

    fn remember(&mut self, before: Before) {
        self.before.push(before);
        if self.before.len() > CHANGES {
            self.before.remove(0);
        }
    }

    /// Follows the pointer, so it is one change for as long as the button is down.
    fn color_clay(&mut self, clay: [u8; 3]) {
        if clay == self.clay {
            return;
        }
        if self.tuning.is_none() {
            self.remember(Before {
                choices: self.choices_now(),
                folders: None,
                panels: None,
            });
        }
        self.clay = clay;
        self.tuning = Some(Tuning::Clay);
        self.redraw();
    }

    /// The same, and it can be undone.
    fn change_choices(
        &mut self,
        choices: Choices,
        folders: Option<Folders>,
        panels: Option<Panels>,
    ) {
        let before = Before {
            choices: self.choices_now(),
            folders: folders.is_some().then(|| self.prefs.folders()),
            panels: panels.is_some().then(|| self.prefs.panels()),
        };
        let is_same = folders == before.folders && panels == before.panels;
        if before.choices == choices && is_same {
            return;
        }
        self.remember(before);
        self.put_choices(choices);
        if let Some(folders) = folders {
            self.prefs.keep_folders(&folders);
        }
        if let Some(panels) = panels {
            self.bring_panels(&panels);
        }
    }

    pub(super) fn prefer(&mut self, what: Preference) {
        let mut choices = self.choices_now();
        let keymap = &mut choices.keymap;
        match what {
            Preference::Keys(id, keys) => keymap.set(&id, keys),
            Preference::Reset(id) => {
                let entries = self.entries();
                let entry = entries.iter().find(|entry| entry.id == id);
                keymap.reset(&id, entry.map_or(&[], |entry| &entry.at_first));
            }
            Preference::ResetAllKeys => *keymap = Keymap::default(),
            Preference::Cap(role, cap) => keymap.set_cap(role, cap),
            Preference::Clay(clay) => return self.color_clay(clay),
            Preference::Keymap(keymap) => {
                // A recording starts, and there is nothing to go back to.
                self.keymap = keymap;
                return;
            }
            Preference::Export(is_whole) => return self.ask_where_to_export_prefs(is_whole),
            Preference::Import => {
                let dialog = Self::prefs_dialog().set_title("Which preferences?");
                return self.ask_for_file(dialog, Wants::Open, Picked::PrefsFrom);
            }
            Preference::Take(taken) => {
                let import = self.import.take();
                let panels = import.as_ref().and_then(|import| import.panels.clone());
                let panels = panels.filter(|panels| *panels != self.prefs.panels());
                let now = self.prefs.folders();
                let folders = import.map(|import| Folders {
                    project: import.folders.project.or(now.project.clone()),
                    unreal: import.folders.unreal.or(now.unreal.clone()),
                    godot: import.folders.godot.or(now.godot.clone()),
                });
                let folders = folders.filter(|folders| *folders != now);
                return self.change_choices(*taken, folders, panels);
            }
            Preference::Leave => {
                self.import = None;
                return self.redraw();
            }
            Preference::Undo => {
                if let Some(before) = self.before.pop() {
                    self.put_choices(before.choices);
                    if let Some(folders) = before.folders {
                        self.prefs.keep_folders(&folders);
                    }
                    if let Some(panels) = before.panels {
                        self.bring_panels(&panels);
                    }
                }
                return;
            }
        }
        self.change_choices(choices, None, None);
    }

    fn prefs_dialog() -> rfd::AsyncFileDialog {
        let dialog = rfd::AsyncFileDialog::new().add_filter("Preferences", &["toml"]);
        let folder = shelf::documents();
        match folder.is_dir() {
            true => dialog.set_directory(folder),
            false => dialog,
        }
    }

    fn ask_where_to_export_prefs(&mut self, is_whole: bool) {
        let dialog = Self::prefs_dialog().set_file_name("Flesh Carver preferences.toml");
        self.ask_for_file(dialog, Wants::Save, move |path| Picked::PrefsTo {
            path,
            is_whole,
        });
    }

    pub(super) fn export_prefs(&mut self, picked: &Path, is_whole: bool) {
        let mut path = picked.to_owned();
        if path
            .extension()
            .is_none_or(|end| !end.eq_ignore_ascii_case("toml"))
        {
            path.as_mut_os_string().push(".toml");
            // The dialog only asked about the name without the ending.
            if path.exists() {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                return self.say(format!("There already is a {name}. Pick another name."));
            }
        }
        let (folders, panels) = (self.prefs.folders(), self.prefs.panels());
        let own = is_whole.then_some((&folders, &panels));
        let text = prefs::exported(&self.choices_now(), own);
        self.say(match std::fs::write(&path, text) {
            Ok(()) => format!("Your preferences are in {}", path.display()),
            Err(error) => format!("Nothing was exported: {error}"),
        });
    }

    /// Reads a file with preferences, and shows what would change.
    pub fn read_prefs(&mut self, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let import = std::fs::read(path)
            .map_err(|error| format!("It could not be read: {error}"))
            .and_then(|bytes| {
                let text = String::from_utf8_lossy(&bytes);
                // Some editors on Windows put this in front.
                let text = text.trim_start_matches('\u{feff}');
                let desk = self.desk();
                Import::read(&name, text, &self.choices_now(), |keymap| {
                    commands::entries(&desk, keymap)
                })
            });
        match import {
            Ok(import) => self.import = Some(import),
            Err(why) => self.say(why),
        }
        self.redraw();
    }
}
