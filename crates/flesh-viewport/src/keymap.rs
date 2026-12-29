//! Which key does what: what comes with the program, and what the artist made of it.
//!
//! [`commands`](crate::commands) says which keys a command has at first, and everything that
//! shows or takes a key asks the [`Keymap`] here. Texts are written with the keys that things
//! have at first, and [`Keymap::say`] puts in the ones that they have now.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    desk::command,
    hand::{Key, Modifiers},
};

/// A key, and what to hold down with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Keys {
    /// Ctrl or Cmd.
    has_command: bool,
    has_shift: bool,
    has_alt: bool,
    key: Key,
}

/// The keys that are not letters or signs, as they are called in a file, on the screen and in
/// [`Key::Other`].
const NAMES: [(&str, &str); 20] = [
    ("Tab", "tab"),
    ("Home", "home"),
    ("End", "end"),
    ("Insert", "insert"),
    ("Left", "left"),
    ("Right", "right"),
    ("Up", "up"),
    ("Down", "down"),
    ("Menu", "menu"),
    ("F2", "f2"),
    ("F3", "f3"),
    ("F4", "f4"),
    ("F5", "f5"),
    ("F6", "f6"),
    ("F7", "f7"),
    ("F8", "f8"),
    ("F9", "f9"),
    ("F10", "f10"),
    ("F11", "f11"),
    ("F12", "f12"),
];

/// Whether [`Key::Other`] has a name for this key.
pub fn is_known(key: &str) -> bool {
    NAMES.iter().any(|(_, own)| *own == key)
}

fn name(key: &Key) -> String {
    match key.as_ref() {
        Key::Character(key) => key.to_uppercase(),
        Key::Enter => "Enter".to_owned(),
        Key::Escape => "Esc".to_owned(),
        Key::Space => "Space".to_owned(),
        Key::Delete => "Delete".to_owned(),
        Key::Backspace => "Backspace".to_owned(),
        Key::PageUp => "Page Up".to_owned(),
        Key::PageDown => "Page Down".to_owned(),
        Key::F1 => "F1".to_owned(),
        Key::Other(key) => {
            let known = NAMES.iter().find(|(_, own)| *own == key);
            known.map_or(key, |(name, _)| *name).to_owned()
        }
    }
}

fn named(name: &str) -> Option<Key> {
    let is = |other: &str| other.eq_ignore_ascii_case(name);
    let plain = [
        ("Enter", Key::Enter),
        ("Esc", Key::Escape),
        ("Escape", Key::Escape),
        ("Space", Key::Space),
        ("Delete", Key::Delete),
        ("Backspace", Key::Backspace),
        ("Page Up", Key::PageUp),
        ("PageUp", Key::PageUp),
        ("Page Down", Key::PageDown),
        ("PageDown", Key::PageDown),
        ("F1", Key::F1),
    ];
    if let Some((_, key)) = plain.into_iter().find(|(own, _)| is(own)) {
        return Some(key);
    }
    if let Some((_, key)) = NAMES.iter().find(|(own, _)| is(own)) {
        return Some(Key::Other((*key).to_owned()));
    }
    let mut letters = name.chars();
    let one = letters.next()?;
    let is_sign = !one.is_whitespace() && !one.is_control();
    (is_sign && letters.next().is_none()).then(|| Key::Character(one.to_lowercase().collect()))
}

impl Keys {
    pub const fn new(key: Key) -> Self {
        Self {
            has_command: false,
            has_shift: false,
            has_alt: false,
            key,
        }
    }

    pub fn plain(key: impl Into<String>) -> Self {
        Self::new(Key::Character(key.into()))
    }

    pub fn with_command(key: &str) -> Self {
        Self {
            has_command: true,
            ..Self::plain(key)
        }
    }

    pub fn with_both(key: &str) -> Self {
        Self {
            has_shift: true,
            ..Self::with_command(key)
        }
    }

    /// What is down when this key is pressed.
    pub fn pressed(key: &Key, held: Modifiers) -> Self {
        let has_command = held.control_key() || held.super_key();
        let key = match key {
            Key::Character(text) => Key::Character(text.to_lowercase()),
            key => key.clone(),
        };
        // Shift is already in a sign, such as the question mark, but not in a letter.
        let is_sign =
            matches!(&key, Key::Character(text) if !text.chars().all(char::is_alphabetic));
        let types = !has_command && !held.alt_key();
        Self {
            has_command,
            has_shift: held.shift_key() && !(is_sign && types),
            has_alt: held.alt_key(),
            key,
        }
    }

    /// Only the key, with nothing held.
    #[must_use]
    pub fn bare(self) -> Self {
        Self::new(self.key)
    }

    pub fn is_escape(&self) -> bool {
        *self == Self::new(Key::Escape)
    }

    pub fn has_command(&self) -> bool {
        self.has_command
    }

    fn written(&self, [control, alt]: [&str; 2]) -> String {
        let held = [
            (self.has_command, control),
            (self.has_shift, "Shift"),
            (self.has_alt, alt),
        ];
        let held = held.iter().filter(|(is_held, _)| *is_held);
        held.map(|(_, name)| format!("{name}+")).collect::<String>() + &name(&self.key)
    }

    /// As it is printed on the keyboard at hand.
    pub fn label(&self) -> String {
        self.written([Cap::Ctrl.label(), Cap::Alt.label()])
    }

    /// The same on every computer, for files.
    pub fn text(&self) -> String {
        self.written(["Ctrl", "Alt"])
    }

    /// Takes what [`text`](Self::text) and [`label`](Self::label) write.
    pub fn parse(text: &str) -> Option<Self> {
        let mut rest = text.trim();
        let mut keys = Self::new(Key::Space);
        // A plus at the end is the key itself.
        while let Some((held, more)) = rest.split_once('+').filter(|(held, _)| !held.is_empty()) {
            let more = more.trim_start();
            match held.trim().to_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => keys.has_command = true,
                "shift" => keys.has_shift = true,
                "alt" | "option" => keys.has_alt = true,
                _ => return None,
            }
            rest = more;
        }
        keys.key = named(rest)?;
        Some(keys)
    }
}

impl From<Keys> for String {
    fn from(keys: Keys) -> Self {
        keys.text()
    }
}

impl TryFrom<String> for Keys {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).ok_or_else(|| format!("{text:?} is no key"))
    }
}

/// What holding a key does to a drag, a click or the wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Make,
    Smooth,
    Opposite,
}

impl Role {
    pub const ALL: [Self; 3] = [Self::Make, Self::Smooth, Self::Opposite];

    /// What it is called in files, and what its command is.
    pub fn id(self) -> &'static str {
        match self {
            Self::Make => "make",
            Self::Smooth => "smooth",
            Self::Opposite => "opposite",
        }
    }
}

/// The keys that can be held for those.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cap {
    /// Cmd on a Mac.
    Ctrl,
    Shift,
    Alt,
}

impl Cap {
    pub const ALL: [Self; 3] = [Self::Ctrl, Self::Shift, Self::Alt];

    /// The same on every computer, for files.
    pub fn text(self) -> &'static str {
        match self {
            Self::Ctrl => "Ctrl",
            Self::Shift => "Shift",
            Self::Alt => "Alt",
        }
    }

    /// As it is printed on the keyboard at hand.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ctrl => command(),
            Self::Alt if cfg!(target_os = "macos") => "Option",
            cap => cap.text(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let is = |other: &str| other.eq_ignore_ascii_case(text.trim());
        match () {
            () if is("ctrl") || is("cmd") => Some(Self::Ctrl),
            () if is("shift") => Some(Self::Shift),
            () if is("alt") || is("option") => Some(Self::Alt),
            () => None,
        }
    }

    /// The one that is down, if it is only one.
    pub fn held(held: Modifiers) -> Option<Self> {
        let down = [
            held.control_key() || held.super_key(),
            held.shift_key(),
            held.alt_key(),
        ];
        let mut down = Self::ALL.into_iter().zip(down).filter(|(_, is)| *is);
        let (cap, _) = down.next()?;
        down.next().is_none().then_some(cap)
    }
}

/// Leaves a joint while a limb is pulled. It shares its key with what only works with nothing
/// in hand.
pub const PLANT: &str = "leave-joint";
pub const FIND: &str = "find";
pub const MARK: &str = "this-sucks";
/// What else works in the middle of a drag.
const IN_HAND: [&str; 6] = [
    "wider",
    "narrower",
    MARK,
    "slide-the-view",
    "zoom-the-view",
    "tune-the-brush",
];

/// Whether the same key cannot be for both.
fn clash(one: &str, other: &str) -> bool {
    match (one == PLANT, other == PLANT) {
        (true, true) => false,
        (true, false) => IN_HAND.contains(&other),
        (false, true) => IN_HAND.contains(&one),
        (false, false) => one != other,
    }
}

/// The keys in texts between backticks, and the commands that they stand for.
pub(crate) const IN_TEXTS: [(&str, &str); 13] = [
    ("Delete", "delete"),
    ("Space", PLANT),
    ("O", "isolate"),
    ("F1", "help-on-this-tool"),
    ("B", "show-bones"),
    ("G", "show-ground"),
    ("L", "park-the-light"),
    ("M", "mirror"),
    ("N", "animate"),
    ("P", "play"),
    ("I", "move-set-a-key-here"),
    ("T", MARK),
    (",", "last-view"),
];

/// Whether a text may have this key between backticks.
pub fn is_for_texts(key: &str) -> bool {
    key == "Esc" || Cap::parse(key).is_some() || IN_TEXTS.iter().any(|(own, _)| *own == key)
}

/// What the artist changed about the keys. By default nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keymap {
    /// The keys of a command, by its id. None at all is a choice too.
    own: BTreeMap<String, Vec<Keys>>,
    /// The key for each [`Role`].
    caps: [Cap; 3],
}

impl Default for Keymap {
    fn default() -> Self {
        Self {
            own: BTreeMap::new(),
            caps: Cap::ALL,
        }
    }
}

impl Keymap {
    pub fn own(&self) -> &BTreeMap<String, Vec<Keys>> {
        &self.own
    }

    pub fn is_changed(&self, id: &str) -> bool {
        self.own.contains_key(id)
    }

    /// The keys of a command that has these at first. What the artist gave to another one is
    /// no longer among them.
    pub fn keys(&self, id: &str, at_first: &[Keys]) -> Vec<Keys> {
        if let Some(own) = self.own.get(id) {
            return own.clone();
        }
        let is_free = |keys: &&Keys| {
            let mut others = self.own.iter().filter(|(other, _)| clash(id, other));
            !others.any(|(_, own)| own.contains(keys))
        };
        at_first.iter().filter(is_free).cloned().collect()
    }

    /// Whether a key that is pressed is one of these. Shift and Alt do not matter unless they
    /// make it the key of something else: a hand on the creature may have them down.
    pub fn fits(&self, keys: &[Keys], pressed: &Keys) -> bool {
        if keys.contains(pressed) {
            return true;
        }
        let loose = Keys {
            has_shift: pressed.has_shift && pressed.has_command,
            has_alt: false,
            ..pressed.clone()
        };
        keys.contains(&loose) && !self.own.values().flatten().any(|own| own == pressed)
    }

    /// Whether this key does what has these keys at first.
    pub fn does(&self, id: &str, at_first: &[Keys], key: &Key, held: Modifiers) -> bool {
        self.fits(&self.keys(id, at_first), &Keys::pressed(key, held))
    }

    /// Gives a command these keys, and takes them from all others.
    pub fn set(&mut self, id: &str, keys: Vec<Keys>) {
        for (other, own) in &mut self.own {
            if clash(id, other) {
                own.retain(|own| !keys.contains(own));
            }
        }
        self.own.insert(id.to_owned(), keys);
    }

    /// Gives a command the keys that it has at first, and takes those from all others.
    pub fn reset(&mut self, id: &str, at_first: &[Keys]) {
        self.set(id, at_first.to_vec());
        self.own.remove(id);
    }

    /// Whether a key is there already for something that it clashes with.
    pub fn is_taken(&self, id: &str, keys: &Keys) -> bool {
        let mut others = self.own.iter().filter(|(other, _)| clash(id, other));
        others.any(|(_, own)| own.contains(keys))
    }

    /// Which of these commands, given by their ids and their keys, have this key already.
    pub fn rivals<'a>(
        id: &str,
        keys: &Keys,
        all: impl Iterator<Item = (&'a str, &'a [Keys])>,
    ) -> Vec<&'a str> {
        let is_rival = |(other, own): &(&str, &[Keys])| clash(id, other) && own.contains(keys);
        all.filter(is_rival).map(|(other, _)| other).collect()
    }

    pub fn cap(&self, role: Role) -> Cap {
        self.caps[role as usize]
    }

    /// Holding this key does that now. What it did before moves to the key that is free now, so
    /// that nothing is ever lost.
    pub fn set_cap(&mut self, role: Role, cap: Cap) {
        let before = self.cap(role);
        if let Some(other) = self.caps.iter().position(|own| *own == cap) {
            self.caps[other] = before;
        }
        self.caps[role as usize] = cap;
    }

    /// The keys that are down, as what they mean to a drag: Ctrl for [`Role::Make`], Shift for
    /// [`Role::Smooth`] and Alt for [`Role::Opposite`]. `has_cmd` is whether shortcuts go with
    /// Cmd.
    pub fn hand(&self, down: Modifiers, has_cmd: bool) -> Modifiers {
        if self.caps == Cap::ALL {
            return down;
        }
        let is_down = |role: Role| match self.cap(role) {
            Cap::Ctrl if has_cmd => down.super_key(),
            Cap::Ctrl => down.control_key(),
            Cap::Shift => down.shift_key(),
            Cap::Alt => down.alt_key(),
        };
        let makes = is_down(Role::Make);
        Modifiers {
            control: makes,
            logo: makes,
            shift: is_down(Role::Smooth),
            alt: is_down(Role::Opposite),
        }
    }

    /// The key to hold to make something, as it is printed on the keyboard.
    pub fn make(&self) -> &'static str {
        self.cap(Role::Make).label()
    }

    /// A text with the keys as they are now. In the text, Ctrl, Shift and Alt are the keys that
    /// are held at first, and other keys are between backticks. Do it only once to a text.
    pub fn say(&self, text: &str) -> String {
        let mut said = String::new();
        let mut leaves_out = false;
        for (i, part) in text.split('`').enumerate() {
            let part = match std::mem::take(&mut leaves_out) {
                true => part.strip_prefix(')').unwrap_or(part),
                false => part,
            };
            let known = IN_TEXTS.iter().find(|(key, _)| i % 2 == 1 && *key == part);
            if let Some((key, id)) = known {
                let at_first = Keys::parse(key).into_iter().collect::<Vec<_>>();
                match self.keys(id, &at_first).first() {
                    Some(keys) => said += &format!("`{}`", keys.label()),
                    // Nothing else is between those brackets.
                    None if said.ends_with(" (") => {
                        said.truncate(said.len() - 2);
                        leaves_out = true;
                    }
                    // It can still be found by its name.
                    None => said += &format!("**{}**", id.replace('-', " ")),
                }
                continue;
            }
            let part = self.with_caps(part);
            if i % 2 == 1 {
                said += &format!("`{part}`");
            } else {
                said += &part;
            }
        }
        said
    }

    /// The same for a text without any marks in it.
    pub fn tell(&self, text: &str) -> String {
        self.say(text).replace(['`', '*'], "")
    }

    fn with_caps(&self, text: &str) -> String {
        let is_part = |c: char| c.is_alphanumeric();
        let mut said = String::new();
        let mut rest = text;
        while let Some(start) = rest.find(is_part) {
            let (before, from) = rest.split_at(start);
            let end = from.find(|c| !is_part(c)).unwrap_or(from.len());
            let (word, after) = from.split_at(end);
            said += before;
            said += match word {
                "Ctrl" => self.cap(Role::Make).label(),
                "Shift" => self.cap(Role::Smooth).label(),
                "Alt" => self.cap(Role::Opposite).label(),
                word => word,
            };
            rest = after;
        }
        said + rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Keys {
        Keys::parse(text).unwrap()
    }

    const SHIFT: Modifiers = Modifiers {
        shift: true,
        control: false,
        alt: false,
        logo: false,
    };

    #[test]
    fn keys_are_written_and_read() {
        for text in [
            "B",
            "Ctrl+Z",
            "Ctrl+Shift+P",
            "Alt+F5",
            "Ctrl++",
            "+",
            "Page Up",
            "Shift+Space",
            "É",
        ] {
            assert_eq!(keys(text).text(), text);
            assert_eq!(Keys::parse(&keys(text).label()), Some(keys(text)));
        }
        assert_eq!(keys("cmd+z"), keys("Ctrl+Z"));
        for text in ["", "Ctrl+", "Hyper+B", "BB", " "] {
            assert_eq!(Keys::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_key_goes_to_whoever_got_it_last() {
        let mut map = Keymap::default();
        let bones = [keys("B")];
        map.set("mirror", vec![keys("B")]);
        assert_eq!(map.keys("mirror", &[keys("M")]), [keys("B")]);
        assert!(map.keys("bones", &bones).is_empty());
        map.set("ground", vec![keys("B"), keys("F5")]);
        assert!(map.keys("mirror", &[keys("M")]).is_empty());
        // Back to the first key, wherever that has gone since.
        map.reset("bones", &bones);
        assert_eq!(map.keys("bones", &bones), bones);
        assert_eq!(map.keys("ground", &[]), [keys("F5")]);
        assert!(!map.is_changed("bones"));
    }

    #[test]
    fn a_joint_can_have_the_key_of_something_that_never_happens_in_a_drag() {
        let mut map = Keymap::default();
        let space = [keys("Space")];
        map.set("whole-creature", space.to_vec());
        assert_eq!(map.keys(PLANT, &space), space);
        map.set("wider", space.to_vec());
        assert!(map.keys(PLANT, &space).is_empty());
    }

    #[test]
    fn shift_and_alt_only_matter_where_they_are_asked_for() {
        let mut map = Keymap::default();
        let [bones, more] = [[keys("B")], [keys("Shift+B")]];
        let big = Key::Character("B".into());
        assert!(map.does("bones", &bones, &big, SHIFT));
        map.set("more", more.to_vec());
        assert!(!map.does("bones", &bones, &big, SHIFT));
        assert!(map.does("more", &[], &big, SHIFT));
        assert!(!map.does(
            "more",
            &[],
            &Key::Character("b".into()),
            Modifiers::default()
        ));
        // A question mark has Shift in it already.
        let asks = Keys::pressed(&Key::Character("?".into()), SHIFT);
        assert_eq!(asks, keys("?"));
    }

    #[test]
    fn keys_to_hold_change_places() {
        let mut map = Keymap::default();
        assert_eq!(map.hand(SHIFT, false), SHIFT);
        map.set_cap(Role::Make, Cap::Shift);
        assert_eq!(map.cap(Role::Smooth), Cap::Ctrl);
        assert_eq!(map.cap(Role::Opposite), Cap::Alt);
        let held = map.hand(SHIFT, false);
        assert!(held.control_key() && !held.shift_key());
        map.set_cap(Role::Make, Cap::Ctrl);
        assert_eq!(map, Keymap::default());
    }

    #[test]
    fn a_key_in_brackets_goes_with_them() {
        let mut keymap = Keymap::default();
        assert_eq!(keymap.tell("Both sides (`M`). Yes"), "Both sides (M). Yes");
        keymap.set("mirror", Vec::new());
        assert_eq!(keymap.tell("Both sides (`M`). Yes"), "Both sides. Yes");
    }

    #[test]
    fn texts_have_the_keys_of_now() {
        let mut map = Keymap::default();
        let text = "Hold `Ctrl` and Shift-click. `Delete` it, or press `Esc`. Shifty.";
        map.set_cap(Role::Make, Cap::Shift);
        map.set("delete", vec![keys("F5")]);
        let ctrl = Cap::Ctrl.label();
        let said = format!("Hold `Shift` and {ctrl}-click. `F5` it, or press `Esc`. Shifty.");
        assert_eq!(map.say(text), said);
        map.set("delete", Vec::new());
        assert!(map.say(text).contains("**delete** it"));
    }
}
