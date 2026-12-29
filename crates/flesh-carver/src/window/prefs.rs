//! The page with the preferences: the hints, the base clay, every command with its keys, and taking all of
//! that to another computer.
//!
//! A click on a key waits for the new one. If something has that already, it says what, and asks.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, LazyLock},
};

use flesh_viewport::{
    base_clay,
    colors::{ALARM, BONE, Color, DIM, EDGE, OXBLOOD, PANEL, RAISED},
    commands::{Changes, Command, Entry, Keys},
    desk::Action,
    find,
    hand::{Key, Modifiers},
    keymap::{Cap, Keymap, Role},
    place::Panels,
    portrait,
    prefs::{Import, Preference},
};
use gpui::{
    AnyElement, Bounds, Context, Entity, Focusable, FontWeight, Pixels, RenderImage, SharedString,
    Subscription, UniformListScrollHandle, Window, div, img, prelude::*, px, uniform_list,
};
use gpui_component::input::{Escape, Input, InputEvent, InputState};

use super::{Shell, button_like, card, over_all, plate};
use crate::{
    colors::Picker,
    help::rich,
    look::{self, DEEP, with_tip},
    paint::color as tint,
};

const ROW: f32 = 46.0;

/// A ball of each ready clay. Made once, because GPUI keeps every picture that it ever drew.
static BALLS: LazyLock<Vec<Option<Arc<RenderImage>>>> = LazyLock::new(|| {
    let balls = base_clay::READY.iter().map(|(_, clay)| {
        // As bright as the light over the creature makes it.
        let rgb = clay.map(|part| (1.5 * f32::from(part)).min(255.0) as u8);
        look::clay_ball("Clay", Some(Color { rgb, strength: 1.0 }))
    });
    balls.collect()
});

/// A new key that something has already.
struct Clash {
    id: String,
    keys: Keys,
    /// What has it, as the artist knows it.
    owners: Vec<String>,
    /// Whether it is the key that the command had at first, so that it goes back to that.
    is_reset: bool,
}

pub struct Preferences {
    field: Entity<InputState>,
    list: UniformListScrollHandle,
    only_changed: bool,
    /// The command that the next key is for.
    waiting: Option<String>,
    clash: Option<Clash>,
    /// Whether it asks what to export.
    exports: bool,
    /// Whether it shows the colors for clay, beside the creature.
    shows_clay: bool,
    /// Where the rows of buttons are, for the tests.
    places: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// How many bytes the small pictures of creatures take up, once the disk has said so.
    pictures: Option<u64>,
    /// What just happened.
    told: Option<String>,
    _typed: Subscription,
}

#[cfg(test)]
impl Preferences {
    pub(super) fn clash_with(&self) -> &[String] {
        self.clash.as_ref().map_or(&[], |clash| &clash.owners)
    }

    pub(super) fn places(&self) -> Vec<Bounds<Pixels>> {
        self.places.borrow().clone()
    }
}

/// A line of the list.
enum Line {
    Title(&'static str),
    Entry(Entry),
}

/// What fits what was typed. A key finds what has it.
fn lines(entries: Vec<Entry>, text: &str, only_changed: bool, keymap: &Keymap) -> Vec<Line> {
    let mut entries = entries;
    if only_changed {
        entries.retain(|entry| entry.is_changed(keymap));
    }
    let text = text.trim();
    if text.is_empty() {
        let mut lines = Vec::new();
        let mut part = "";
        for entry in entries {
            if entry.part != part {
                part = entry.part;
                lines.push(Line::Title(part));
            }
            lines.push(Line::Entry(entry));
        }
        return lines;
    }
    let has_it = |entry: &Entry| match entry.changes {
        Changes::Cap(role) => Cap::parse(text) == Some(keymap.cap(role)),
        _ => Keys::parse(text).is_some_and(|keys| entry.command.keys.contains(&keys)),
    };
    let commands: Vec<Command> = entries.iter().map(|entry| entry.command.clone()).collect();
    let place = |one: &Command| commands.iter().position(|other| std::ptr::eq(other, one));
    let mut order: Vec<usize> = (0..entries.len())
        .filter(|i| has_it(&entries[*i]))
        .collect();
    for found in find::find(&commands, text, &[]) {
        let at = place(found.command);
        order.extend(at.filter(|at| !order.contains(at)));
    }
    let mut entries: Vec<_> = entries.into_iter().map(Some).collect();
    let found = order.into_iter().filter_map(|i| entries[i].take());
    found.map(Line::Entry).collect()
}

/// How much of the disk that is, for people.
fn amount(bytes: u64) -> String {
    match bytes as f64 / 1e6 {
        0.0 => "0 MB".to_owned(),
        few if few < 1.0 => "less than 1 MB".to_owned(),
        many => format!("{many:.0} MB"),
    }
}

impl Shell {
    pub fn open_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preferences.is_some() {
            return;
        }
        self.leave_field(window, cx);
        self.app.look_away();
        let field = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search by name, or type a key such as B")
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        let typed = cx.subscribe_in(&field, window, |shell, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(page) = &shell.preferences {
                    page.list.scroll_to_item(0, gpui::ScrollStrategy::Top);
                }
                cx.notify();
            }
        });
        self.preferences = Some(Preferences {
            field,
            list: UniformListScrollHandle::new(),
            only_changed: false,
            waiting: None,
            clash: None,
            exports: false,
            shows_clay: false,
            places: Rc::default(),
            pictures: None,
            told: None,
            _typed: typed,
        });
        self.app.set_panels(true, true);
        self.weigh_pictures(cx);
        cx.notify();
    }

    pub fn open_base_clay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_preferences(window, cx);
        self.leave_preferences_field(window, cx);
        self.side.picker = Some(Picker::base_clay(self.app.desk().clay));
        if let Some(page) = &mut self.preferences {
            page.shows_clay = true;
            page.waiting = None;
            page.clash = None;
            page.told = None;
        }
        cx.notify();
    }

    fn leave_base_clay(&mut self, cx: &mut Context<Self>) {
        // A drag may still be going on, and ends with the button.
        self.side.picker = None;
        self.app.answer(Vec::new(), None, false);
        if let Some(page) = &mut self.preferences {
            page.shows_clay = false;
        }
        cx.notify();
    }

    fn close_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prefer(Preference::Leave, window, cx);
        self.preferences = None;
        window.focus(&self.focus, cx);
        self.app.set_panels(false, false);
        cx.notify();
    }

    fn prefer(&mut self, what: Preference, window: &mut Window, cx: &mut Context<Self>) {
        self.act(Action::Prefer(what), window, cx);
    }

    fn entry(&self, id: &str) -> Option<Entry> {
        let mut entries = self.app.entries().into_iter();
        entries.find(|entry| entry.id == id)
    }

    pub(super) fn wait_for(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        // Or the field would take the key.
        window.focus(&self.focus, cx);
        if let Some(page) = &mut self.preferences {
            let is_waiting = page.waiting.as_ref() == Some(&id);
            page.waiting = (!is_waiting).then_some(id);
            page.clash = None;
            page.told = None;
        }
        cx.notify();
    }

    /// Whether the page is open, which takes all keys then.
    pub(super) fn preferences_key(
        &mut self,
        key: Option<Key>,
        held: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(page) = &mut self.preferences else {
            return false;
        };
        let waiting = page.waiting.clone();
        if key == Some(Key::Escape) {
            if page.waiting.take().is_some() || page.clash.take().is_some() || page.exports {
                page.exports = false;
            } else if page.shows_clay {
                self.leave_base_clay(cx);
            } else if self.app.import().is_some() {
                self.prefer(Preference::Leave, window, cx);
            } else {
                self.close_preferences(window, cx);
            }
            cx.notify();
            return true;
        }
        if let Some(id) = waiting {
            cx.stop_propagation();
            match key {
                Some(key) => self.offer(&id, Keys::pressed(&key, held), window, cx),
                None => self.tell("That key can't be used. Try another one.", cx),
            }
        }
        true
    }

    /// Ctrl, Shift or Alt went down.
    pub(super) fn preferences_held(
        &mut self,
        held: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = self.preferences.as_ref();
        let waiting = waiting.and_then(|page| page.waiting.clone());
        let entry = waiting.and_then(|id| self.entry(&id));
        let Some(Changes::Cap(role)) = entry.map(|entry| entry.changes) else {
            return;
        };
        if let Some(cap) = Cap::held(held) {
            self.take_cap(role, cap, window, cx);
        }
    }

    fn take_cap(&mut self, role: Role, cap: Cap, window: &mut Window, cx: &mut Context<Self>) {
        let keymap = self.app.desk().keymap;
        let before = keymap.cap(role);
        let other = Role::ALL
            .into_iter()
            .find(|other| keymap.cap(*other) == cap);
        let other = other.filter(|other| *other != role);
        let other = other.and_then(|other| self.entry(other.id()));
        self.prefer(Preference::Cap(role, cap), window, cx);
        if let Some(page) = &mut self.preferences {
            page.waiting = None;
            page.told = other.map(|other| {
                let label = other.command.label;
                format!(
                    "They changed places: \"{label}\" is {} now.",
                    before.label()
                )
            });
        }
        cx.notify();
    }

    fn tell(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.preferences {
            page.told = Some(text.into());
        }
        cx.notify();
    }

    /// Takes this key for a command, or asks if something has it already.
    fn offer(&mut self, id: &str, keys: Keys, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entry(id) else {
            return;
        };
        let keys = match entry.changes {
            Changes::Shortcut => keys,
            Changes::Bare => keys.bare(),
            Changes::Cap(_) => {
                let caps = Cap::ALL.map(Cap::label);
                return self.tell(
                    format!("Press {}, {} or {}.", caps[0], caps[1], caps[2]),
                    cx,
                );
            }
        };
        let owners = self.owners(id, &keys);
        let Some(page) = &mut self.preferences else {
            return;
        };
        page.waiting = None;
        page.told = None;
        if owners.is_empty() {
            self.prefer(Preference::Keys(id.to_owned(), vec![keys]), window, cx);
        } else {
            page.clash = Some(Clash {
                id: id.to_owned(),
                keys,
                owners,
                is_reset: false,
            });
        }
        cx.notify();
    }

    /// The names of everything else that this key does.
    fn owners(&self, id: &str, keys: &Keys) -> Vec<String> {
        let entries = self.app.entries();
        let all = entries
            .iter()
            .map(|entry| (&*entry.id, &*entry.command.keys));
        let rivals = Keymap::rivals(id, keys, all);
        let owns = |entry: &&Entry| rivals.contains(&&*entry.id);
        let owners = entries.iter().filter(owns);
        owners.map(|entry| entry.command.label.clone()).collect()
    }

    pub(super) fn reset_key(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entry(id) else {
            return;
        };
        if let Changes::Cap(role) = entry.changes {
            return self.take_cap(role, Keymap::default().cap(role), window, cx);
        }
        let taken = entry.at_first.iter().find_map(|keys| {
            let owners = self.owners(id, keys);
            (!owners.is_empty()).then(|| (keys.clone(), owners))
        });
        let Some(page) = &mut self.preferences else {
            return;
        };
        page.waiting = None;
        page.told = None;
        page.clash = None;
        if let Some((keys, owners)) = taken {
            page.clash = Some(Clash {
                id: id.to_owned(),
                keys,
                owners,
                is_reset: true,
            });
            return cx.notify();
        }
        self.prefer(Preference::Reset(id.to_owned()), window, cx);
    }

    pub(super) fn settle(&mut self, takes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.preferences.as_mut();
        let Some(clash) = page.and_then(|page| page.clash.take()) else {
            return;
        };
        if takes {
            self.prefer(
                match clash.is_reset {
                    true => Preference::Reset(clash.id),
                    false => Preference::Keys(clash.id, vec![clash.keys]),
                },
                window,
                cx,
            );
            // It can have had others.
            let left = clash.owners.join(", ");
            self.tell(format!("Took it from {left}."), cx);
        }
        cx.notify();
    }

    pub fn show_preferences(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.preferences.as_ref()?;
        if page.shows_clay {
            return Some(self.shows_base_clay(page, cx));
        }
        let import = self.app.import();
        let inside = match (import, page.exports) {
            (Some(import), _) => self.imports(import, cx),
            (None, true) => self.asks_what_to_export(cx),
            (None, false) => self.all_keys(page, cx),
        };
        let room = window.viewport_size();
        let is_asking = import.is_some() || page.exports;
        let height = f32::from(room.height) - 32.0;
        let inside = div()
            .flex()
            .flex_col()
            .gap_3()
            .pt_2()
            .min_h_0()
            // The padding of the card and its title.
            .when(is_asking, |all| all.max_h(px(height - 90.0)))
            .when(!is_asking, |all| all.h(px((height - 90.0).min(640.0))))
            .child(inside);
        let title = match (import, page.exports) {
            (Some(import), _) => format!("Take over {}?", import.name),
            (None, true) => "What should go into the file?".to_owned(),
            (None, false) => "Preferences".to_owned(),
        };
        let all = card(title, String::new(), 760.0, inside)
            .id("preferences")
            // Before the field takes it for itself.
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.preferences_key(Some(Key::Escape), Modifiers::default(), window, cx);
            }));
        Some(all.into_any_element())
    }

    fn all_keys(&self, page: &Preferences, cx: &mut Context<Self>) -> AnyElement {
        let desk = self.app.desk();
        let keymap = desk.keymap;
        let text = page.field.read(cx).value();
        let lines = lines(self.app.entries(), &text, page.only_changed, keymap);
        let nothing = lines.is_empty().then(|| {
            let text = match page.only_changed && text.trim().is_empty() {
                true => "You haven't changed any keys.",
                false => "Nothing is called that. Try another word for it.",
            };
            div().p_2().text_color(tint(DIM)).child(text)
        });
        let count = lines.len();
        let rows = uniform_list(
            "keys",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let shown = lines.get(range).unwrap_or_default().iter();
                shown
                    .map(|line| this.key_line(line, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&page.list)
        .flex_1()
        .min_h_0();
        let shows = desk.shows_help;
        let hints = look::button("hints", shows)
            .child(if shows { "On" } else { "Off" })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.act(Action::ShowHelp(!shows), window, cx);
            }));
        let hints = with_tip(hints, "What the tool does, and which keys to hold");
        let [red, green, blue] = desk.clay;
        let dot = div()
            .size(px(16.0))
            .rounded_full()
            .border_1()
            .border_color(tint(BONE))
            .bg(gpui::rgb(u32::from_be_bytes([0, red, green, blue])));
        let clay = look::button("base clay", false)
            .child(dot)
            .child(base_clay::name(desk.clay))
            .on_click(cx.listener(|this, _, window, cx| this.open_base_clay(window, cx)));
        let clay = with_tip(clay, "The color of everything you haven't painted yet");
        let named = |button: gpui::Stateful<gpui::Div>, what: String| {
            let row = div().flex().flex_none().items_center().gap_2();
            row.child(button).child(what)
        };
        let switches = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_x_5()
            .gap_y_2()
            .child(named(hints, "Hints at the bottom".to_owned()))
            .child(named(clay, "Base clay color".to_owned()))
            .child(self.pictures(page, named, cx));
        let only = page.only_changed;
        let search = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .rounded(px(7.0))
                    .bg(tint(DEEP))
                    .child(Input::new(&page.field).appearance(false)),
            )
            .child(
                look::button("only changed", only)
                    .child("Only what I changed")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(page) = &mut this.preferences {
                            page.only_changed = !page.only_changed;
                            page.list.scroll_to_item(0, gpui::ScrollStrategy::Top);
                        }
                        cx.notify();
                    })),
            );
        let does = |id: &'static str, text: &'static str, tip: &'static str, what: Preference| {
            let button = look::button(id, false).child(text).on_click(
                cx.listener(move |this, _, window, cx| this.prefer(what.clone(), window, cx)),
            );
            with_tip(button, tip)
        };
        let export = look::button("export", false)
            .child("Export")
            .on_click(cx.listener(|this, _, window, cx| this.ask_what_to_export(window, cx)));
        let export = with_tip(export, "Writes your preferences to a file, to take along");
        let import = does(
            "import",
            "Import",
            "Takes over a file like that. It shows you first what would change",
            Preference::Import,
        );
        let undo = match self.app.can_undo_preference() {
            true => does(
                "undo change",
                "Undo",
                "Takes the last change back",
                Preference::Undo,
            ),
            false => {
                look::dead_button("undo change", "You haven't changed anything yet").child("Undo")
            }
        };
        let reset = match *keymap == Keymap::default() {
            true => look::dead_button("reset all", "They all are as they came").child("Reset all"),
            false => does(
                "reset all",
                "Reset all",
                "Every key as it came. Undo brings yours back",
                Preference::ResetAllKeys,
            ),
        };
        let close = look::button("close preferences", true)
            .child("Close")
            .on_click(cx.listener(|this, _, window, cx| this.close_preferences(window, cx)));
        let ends = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(export)
            .child(import)
            .child(undo)
            .child(reset)
            .child(div().flex_1())
            .child(close)
            .on_children_prepainted({
                let places = page.places.clone();
                move |all, _, _| *places.borrow_mut() = all
            });
        // What the app says shows under the page, where nobody sees it.
        let told = page.told.clone().or(desk.message.map(str::to_owned));
        let told = told.map(|told| div().flex_none().text_color(tint(BONE)).child(told));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(switches)
            .child(search)
            .children(nothing)
            .children((count > 0).then_some(rows))
            .children(page.clash.as_ref().map(|clash| self.asks(clash, cx)))
            .children(told)
            .child(ends)
            .into_any_element()
    }

    /// Asks the disk on the side how much the small pictures take up.
    fn weigh_pictures(&self, cx: &mut Context<Self>) {
        let size = cx.background_spawn(async { portrait::size() });
        cx.spawn(async move |this, cx| {
            let size = size.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(page) = &mut this.preferences {
                    page.pictures = Some(size);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn empty_pictures(&mut self, cx: &mut Context<Self>) {
        let emptied = cx.background_spawn(async { portrait::empty() });
        cx.spawn(async move |this, cx| {
            let told = match emptied.await {
                Ok(freed) => format!(
                    "Freed {}. Your creatures are untouched, and the pictures come back as you \
                     open them.",
                    amount(freed)
                ),
                Err(error) => format!("Some of the small pictures are still there: {error}"),
            };
            let _ = this.update(cx, |this, cx| {
                this.tell(told, cx);
                this.weigh_pictures(cx);
            });
        })
        .detach();
    }

    /// Throws out the small pictures, and says how much they take up.
    fn pictures(
        &self,
        page: &Preferences,
        named: impl Fn(gpui::Stateful<gpui::Div>, String) -> gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let empty = match page.pictures {
            Some(1..) => {
                let button = look::button("empty pictures", false)
                    .child("Empty")
                    .on_click(cx.listener(|this, _, _, cx| this.empty_pictures(cx)));
                let more = "Throws out the pictures in Open recent and Prefabs to free the \
                            space. Your creatures stay, and the pictures are made again";
                with_tip(button, more)
            }
            _ => look::dead_button("empty pictures", "There are none").child("Empty"),
        };
        let size = page.pictures.map(|size| format!(", {}", amount(size)));
        named(empty, format!("Small pictures{}", size.unwrap_or_default()))
    }

    /// Beside the creature, which shows the color at once.
    fn shows_base_clay(&self, page: &Preferences, cx: &mut Context<Self>) -> AnyElement {
        let clay = self.app.desk().clay;
        let ready = base_clay::READY.iter().zip(BALLS.iter());
        let ready = ready.map(|((name, color), ball)| {
            let color = *color;
            div()
                .id(*name)
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .py_1()
                .rounded(px(7.0))
                .border_1()
                .border_color(tint(if color == clay { BONE } else { PANEL }))
                .hover(|style| style.bg(tint(EDGE)))
                .cursor_pointer()
                .children(ball.clone().map(|ball| img(ball).size(px(36.0))))
                .child(div().text_size(px(12.0)).whitespace_nowrap().child(*name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.prefer(Preference::Clay(color), window, cx);
                }))
        });
        let ready: Vec<_> = ready.collect();
        let undo = match self.app.can_undo_preference() {
            true => look::button("undo clay", false)
                .child("Undo")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.prefer(Preference::Undo, window, cx);
                })),
            false => {
                look::dead_button("undo clay", "You haven't changed anything yet").child("Undo")
            }
        };
        let done = look::button("clay done", true)
            .child("Done")
            .on_click(cx.listener(|this, _, _, cx| this.leave_base_clay(cx)));
        let ends = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(undo)
            .child(
                div()
                    .flex_1()
                    .text_color(tint(DIM))
                    .child(base_clay::name(clay)),
            )
            .child(done)
            .on_children_prepainted({
                let places = page.places.clone();
                move |all, _, _| *places.borrow_mut() = all
            });
        let more = "Only what you haven't painted. Your creature file stays the same.";
        let inside = div()
            .id("base clay colors")
            .flex()
            .flex_col()
            .gap_2()
            .min_h_0()
            .overflow_y_scroll()
            .child(div().flex_none().text_color(tint(DIM)).child(more))
            .child(div().flex().flex_none().gap_1().children(ready))
            .child(self.base_clay_picker(clay, cx));
        let panel = plate(330.0)
            .p_4()
            .child(div().flex_none().text_xl().child("Base clay color"))
            .child(inside)
            .child(ends);
        over_all()
            .bg(tint(PANEL.faded(0.0)))
            .justify_end()
            .id("base clay page")
            .child(panel)
            .into_any_element()
    }

    /// Says what has the key already.
    fn asks(&self, clash: &Clash, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = self.entry(&clash.id).map(|entry| entry.command.label);
        let text = format!(
            "{} is already the key for {}. Use it for {} instead?",
            clash.keys.label(),
            clash.owners.join(" and "),
            label.unwrap_or_default()
        );
        let answer = |id: &'static str, text: &'static str, takes: bool| {
            look::button(id, takes)
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| this.settle(takes, window, cx)))
        };
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_2()
            .p_2()
            .rounded(px(7.0))
            .bg(tint(RAISED))
            .child(div().flex_1().min_w(px(200.0)).child(text))
            .child(answer("take key", "Use it here", true))
            .child(answer("leave key", "Leave it", false))
    }

    fn key_line(&self, line: &Line, cx: &mut Context<Self>) -> AnyElement {
        let entry = match line {
            Line::Title(title) => {
                return div()
                    .h(px(ROW))
                    .flex()
                    .items_end()
                    .px_2()
                    .pb(px(8.0))
                    .text_color(tint(DIM))
                    .font_weight(FontWeight::BOLD)
                    .child(*title)
                    .into_any_element();
            }
            Line::Entry(entry) => entry,
        };
        let keymap = self.app.desk().keymap;
        let id = entry.id.clone();
        let named = |what: &str| SharedString::from(format!("{what} {id}"));
        let waiting = self.preferences.as_ref();
        let is_waiting = waiting.is_some_and(|page| page.waiting.as_ref() == Some(&id));
        let labels = entry.labels(keymap);
        let is_changed = entry.is_changed(keymap);
        let text = match (is_waiting, labels.is_empty()) {
            (true, _) => "Press a key…".to_owned(),
            (false, true) => "No key".to_owned(),
            (false, false) => labels.join("  or  "),
        };
        let small = |id: SharedString, text: &'static str, tip: &'static str| {
            let button = div()
                .id(id)
                .flex_none()
                .px_2()
                .rounded(px(5.0))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(tint(DIM))
                .hover(|style| style.bg(tint(EDGE)).text_color(tint(BONE)))
                .child(text);
            with_tip(button, tip)
        };
        let reset = is_changed.then(|| {
            let id = id.clone();
            small(named("reset"), "Reset", "Back to the key it came with")
                .on_click(cx.listener(move |this, _, window, cx| this.reset_key(&id, window, cx)))
        });
        let has_none = labels.is_empty() || matches!(entry.changes, Changes::Cap(_));
        let clear = (!has_none).then(|| {
            let id = id.clone();
            small(named("clear"), "Remove", "Leaves it without a key").on_click(cx.listener(
                move |this, _, window, cx| {
                    if let Some(page) = &mut this.preferences {
                        page.waiting = None;
                        page.clash = None;
                        page.told = None;
                    }
                    this.prefer(Preference::Keys(id.clone(), Vec::new()), window, cx);
                },
            ))
        });
        let key = {
            let id = id.clone();
            div()
                .id(named("key"))
                .flex_none()
                .min_w(px(110.0))
                .px_2()
                .h(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .border_1()
                .border_color(tint(if is_waiting || is_changed { BONE } else { EDGE }))
                .bg(tint(if is_waiting { OXBLOOD } else { RAISED }))
                .hover(|style| style.border_color(tint(BONE)))
                .cursor_pointer()
                .when(labels.is_empty() && !is_waiting, |key| {
                    key.text_color(tint(DIM))
                })
                .when(!labels.is_empty(), |key| {
                    key.font_weight(FontWeight::SEMIBOLD)
                })
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.wait_for(id.clone(), window, cx);
                }))
        };
        div()
            .h(px(ROW))
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .border_b_1()
            .border_color(tint(EDGE.faded(0.5)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(entry.command.label.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(tint(DIM))
                            .child(rich(&entry.command.more)),
                    ),
            )
            .children(reset)
            .children(clear)
            .child(key)
            .into_any_element()
    }

    pub(super) fn ask_what_to_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_preferences_field(window, cx);
        if let Some(page) = &mut self.preferences {
            page.exports = true;
            page.waiting = None;
            page.clash = None;
        }
        cx.notify();
    }

    /// A field that no longer shows still has the keyboard, and then no key does anything.
    pub(super) fn leave_preferences_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.preferences.as_ref();
        if page.is_some_and(|page| page.field.focus_handle(cx).is_focused(window)) {
            window.focus(&self.focus, cx);
        }
    }

    fn asks_what_to_export(&self, cx: &mut Context<Self>) -> AnyElement {
        let folders = self.app.folders();
        let named = folders.named();
        let known: Vec<String> = named
            .into_iter()
            .filter_map(|(what, folder)| Some(format!("{what}: {}", folder?.display())))
            .collect();
        let open = "Also has your pinned tools, what is open and folded";
        let own = match known.is_empty() {
            true => format!("{open}."),
            false => format!("{open}, and these folders of yours. {}", known.join(". ")),
        };
        let choice = |text: &'static str, more: String, color, is_whole: bool| {
            let button = button_like(text.into(), color).on_click(cx.listener(
                move |this, _, window, cx| {
                    if let Some(page) = &mut this.preferences {
                        page.exports = false;
                    }
                    this.prefer(Preference::Export(is_whole), window, cx);
                },
            ));
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_1()
                .child(button)
                .child(div().text_color(tint(DIM)).child(more))
        };
        let shared = "Your keys and how things look. Nothing about you or your computer.";
        let back = button_like("Back".into(), PANEL).on_click(cx.listener(|this, _, _, cx| {
            if let Some(page) = &mut this.preferences {
                page.exports = false;
            }
            cx.notify();
        }));
        div()
            .id("what to export")
            .flex()
            .flex_col()
            .items_start()
            .gap_4()
            .overflow_y_scroll()
            .child(choice("Everything, for myself", own, OXBLOOD, true))
            .child(choice(
                "Only settings, to share",
                shared.to_owned(),
                RAISED,
                false,
            ))
            .child(back)
            .into_any_element()
    }

    /// What would change with a file, before it does.
    fn imports(&self, import: &Import, cx: &mut Context<Self>) -> AnyElement {
        let now = self.app.folders();
        let folders = import.folders.named().into_iter().zip(now.named());
        let folders = folders.filter_map(|((what, new), (_, old))| {
            let new = new.filter(|new| Some(*new) != old)?;
            let shown = |folder: Option<&std::path::Path>| {
                folder.map_or("not set".to_owned(), |folder| folder.display().to_string())
            };
            Some((what.to_owned(), shown(old), shown(Some(new))))
        });
        let now = self.app.panels();
        let mut panels = Vec::new();
        if let Some(new) = &import.panels {
            let pins = |panels: &Panels| match &panels.pins {
                None => "as they came".to_owned(),
                Some(pins) if pins.is_empty() => "none".to_owned(),
                Some(pins) => pins.join(", "),
            };
            if new.pins != now.pins {
                panels.push(("Pinned tools".to_owned(), pins(&now), pins(new)));
            }
            let open =
                |panels: &Panels| (panels.hides_settings, panels.help, panels.folded.clone());
            if open(new) != open(&now) {
                let what = "What is open and folded".to_owned();
                panels.push((what, "as it is".to_owned(), "as in the file".to_owned()));
            }
        }
        let changes = import.changes.iter();
        let changes = changes.map(|one| (one.what.clone(), one.from.clone(), one.to.clone()));
        let rows: Vec<_> = changes
            .chain(folders)
            .chain(panels)
            .map(|(what, from, to)| {
                div()
                    .flex()
                    .flex_none()
                    .gap_3()
                    .child(div().flex_1().min_w_0().child(what))
                    .child(div().text_color(tint(DIM)).child(from))
                    .child(div().text_color(tint(DIM)).child("→"))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(to))
            })
            .collect();
        let has_any = !rows.is_empty();
        let intro = match has_any {
            true => "This is what changes. Undo brings yours back.",
            false => "It's the same as what you have, so nothing would change.",
        };
        let skipped = (!import.skipped.is_empty()).then(|| {
            let lines = import.skipped.iter().map(|why| div().child(why.clone()));
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_1()
                .pt_2()
                .child(
                    div()
                        .text_color(tint(ALARM))
                        .child("What can't be taken over"),
                )
                .children(lines)
        });
        let choices = import.choices.clone();
        let take = has_any.then(|| {
            button_like("Take it over".into(), OXBLOOD).on_click(cx.listener(
                move |this, _, window, cx| {
                    let taken = Preference::Take(Box::new(choices.clone()));
                    this.prefer(taken, window, cx);
                    this.tell("Done. Undo brings back what you had.", cx);
                },
            ))
        });
        let leave = button_like(if has_any { "Leave mine" } else { "Close" }.into(), RAISED)
            .on_click(cx.listener(|this, _, window, cx| {
                this.prefer(Preference::Leave, window, cx);
            }));
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .gap_3()
            .child(div().flex_none().text_color(tint(DIM)).child(intro))
            .child(
                div()
                    .id("changes")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .gap_1()
                    .overflow_y_scroll()
                    .children(rows)
                    .children(skipped),
            )
            .child(div().flex().flex_none().gap_2().children(take).child(leave))
            .into_any_element()
    }
}
