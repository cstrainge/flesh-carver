//! What the tool in hand does, and what each key does with it, for the line at the bottom.
//!
//! Texts may have `**strong words**` and `` `keys` `` in them. See [`spans`].

use flesh_kernel::Brush;

use crate::{
    FacePart, Feature, Growth, Pull, Tool,
    deed::Deed,
    desk::Desk,
    hand::Modifiers,
    keymap::{Cap, Keymap, Role},
    page::Topic,
    studio::HairWay,
};

/// What there is a help card about now.
pub fn topic(desk: &Desk<'_>) -> Topic {
    let has_brush = desk.tool == Tool::Sculpt && !desk.picks_strokes;
    Topic {
        tool: desk.tool,
        brush: has_brush.then_some(desk.brushes.picked),
    }
}

/// What the hand does while a key is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum With {
    Drag,
    Click,
    Scroll,
}

/// A key that changes what the hand does.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// With Cmd as Ctrl. See [`plain`].
    pub held: Modifiers,
    /// Those keys, as they are printed on the keyboard.
    pub caps: Vec<&'static str>,
    pub with: With,
    /// What comes of it, in a word or three.
    pub short: String,
    /// The same as a sentence, for while the key is down.
    pub long: String,
}

impl Way {
    /// Whether a click can hold the key instead of a finger. The wheel has sliders for that.
    pub fn can_stay(&self) -> bool {
        self.with != With::Scroll
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Help {
    pub name: String,
    /// What a drag or a click does now, which depends on the keys that are down.
    pub now: String,
    /// Whether that is about the keys that are down.
    pub is_held: bool,
    /// What else there is to know.
    pub more: String,
    pub ways: Vec<Way>,
}

impl Help {
    /// All of it, for where there is no room to show it.
    pub fn whole(&self) -> String {
        let mut whole = format!("**{}** {}", self.name, self.now);
        if !self.more.is_empty() {
            whole.push(' ');
            whole.push_str(&self.more);
        }
        for way in &self.ways {
            let with = match way.with {
                With::Drag => "drag",
                With::Click => "click",
                With::Scroll => "scroll",
            };
            let keys = way.caps.join("` `");
            whole.push_str(&format!("\n`{keys}` {with}: {}", way.short));
        }
        whole
    }
}

/// How a piece of text looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Plain,
    Strong,
    Key,
}

/// The pieces of a text with `**strong words**` and `` `keys` `` in it, without the signs.
pub fn spans(text: &str) -> Vec<(Style, &str)> {
    let mut spans = Vec::new();
    for (i, part) in text.split("**").enumerate() {
        for (j, part) in part.split('`').enumerate() {
            let style = match (i % 2, j % 2) {
                (_, 1) => Style::Key,
                (1, _) => Style::Strong,
                _ => Style::Plain,
            };
            if !part.is_empty() {
                spans.push((style, part));
            }
        }
    }
    spans
}

/// The same for Ctrl and Cmd, which do the same to a drag.
pub fn plain(held: Modifiers) -> Modifiers {
    Modifiers {
        control: held.control || held.logo,
        logo: false,
        ..held
    }
}

/// The keys to hold for these, as they are printed on the keyboard.
fn caps(keymap: &Keymap, held: Modifiers) -> Vec<&'static str> {
    let held = plain(held);
    let down = [held.control, held.shift, held.alt];
    let mut caps: Vec<Cap> = Role::ALL
        .into_iter()
        .zip(down)
        .filter(|(_, is_down)| *is_down)
        .map(|(role, _)| keymap.cap(role))
        .collect();
    // In the order in which everybody writes them.
    caps.sort_by_key(|cap| *cap as usize);
    caps.into_iter().map(Cap::label).collect()
}

const NONE: Modifiers = Modifiers {
    shift: false,
    control: false,
    alt: false,
    logo: false,
};
const COMMAND: Modifiers = Modifiers {
    control: true,
    ..NONE
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..NONE
};
const ALT: Modifiers = Modifiers { alt: true, ..NONE };

fn way(held: Modifiers, with: With, short: &str, long: &str) -> Way {
    Way {
        held,
        caps: Vec::new(),
        with,
        short: short.to_owned(),
        long: long.to_owned(),
    }
}

pub fn help(desk: &Desk<'_>) -> Help {
    let (name, now, more) = words(desk);
    let mut help = Help {
        name,
        now: desk.keymap.say(&now),
        is_held: false,
        more: desk.keymap.say(more),
        ways: ways(desk),
    };
    let held = plain(desk.held);
    if held != NONE {
        let way = help.ways.iter().find(|way| way.held == held);
        help.now = match way {
            Some(way) => way.long.clone(),
            None => {
                let caps = caps(desk.keymap, held).join("` `");
                format!("`{caps}` changes nothing here.")
            }
        };
        help.is_held = true;
        help.more.clear();
    }
    help
}

fn words(desk: &Desk<'_>) -> (String, String, &'static str) {
    if desk.sets_limits {
        let now = "Click a joint, then drag its dots for how far it goes.";
        return ("Joint limits".to_owned(), now.to_owned(), "");
    }
    if let Some(line) = &desk.timeline {
        let now = if desk.is_playing {
            "Playing. Stop it, or click the line, to work on a frame."
        } else if line.keys.is_empty() {
            "Pose the creature to make the first key. Then click further along and pose it again."
        } else {
            "Posing makes a key at this frame. Drag a key to move it, with `Alt` to copy it."
        };
        return ("Animate".to_owned(), now.to_owned(), "");
    }
    let picked = desk.brushes.picked;
    if desk.tool == Tool::Sculpt && !desk.picks_strokes {
        let look = Deed::in_hand(desk.brushes).look();
        let now = match picked {
            Brush::Move => "Press on a lump and drag it along.".to_owned(),
            Brush::Tug => "Press on flesh and drag it. It gets thin or bulges, and slides over \
                           the bones."
                .to_owned(),
            Brush::Twist => "Press on flesh, then drag right or left to turn it.".to_owned(),
            Brush::Swell => format!("{}. Any way will do.", look.more),
            Brush::Trim => "Drag a line across a part, and the shaded side comes off.".to_owned(),
            _ => format!("Drag on the skin. {}.", look.more),
        };
        return (look.label.to_owned(), now, "");
    }
    let (now, more) = match desk.tool {
        Tool::Select => (
            "Click a part, then drag it over the body. The arrows, ring and square do one thing \
             at a time.",
            "Drag the dot in the middle of a bone to bend it, or a plate's dots to reshape it. \
             Drop one of those on the next to remove it, or on one across to cut the plate.",
        ),
        Tool::Pose if desk.shaped.is_some() => (
            "Drag the face to where this takes it. Press Done when it is there.",
            "",
        ),
        Tool::Pose if !desk.stopped.is_empty() => (
            "The joints in red rings are at their limits and don't bend further.",
            "",
        ),
        Tool::Pose if desk.stop.is_some_and(|stop| stop.is_limit) => (
            "The joint is at its limit. On the right you can let it go further.",
            "",
        ),
        Tool::Pose if desk.face.is_some() => (
            match desk.face.as_ref().map(|face| &face.part) {
                Some(FacePart::Jaw(_)) => "Drag the lower jaw to open or shut the mouth.",
                Some(FacePart::Lids(_)) => "Drag the lid to open or shut the eye.",
                _ => "Drag the eye to turn it.",
            },
            "",
        ),
        Tool::Pose => (
            match desk.pull {
                Pull::Reach => {
                    "Drag a part to swing it from its joint. Drag a ring to bring the whole limb."
                }
                Pull::Draw => {
                    "Press where the bend starts and draw. The limb lies along your line."
                }
                Pull::Stretch => {
                    "Drag the end of a neck, spine or limb to make it longer or shorter."
                }
                Pull::Crack => "Drag what is beyond a joint to bend it past where it should stop.",
            },
            "",
        ),
        Tool::Grow => (
            "Hold `Ctrl` and drag out of the body to pull a new limb from it.",
            "Without the key, a drag moves a joint.",
        ),
        Tool::Fan => match desk.feature {
            Some(Feature::Eye) => (
                "Hold `Ctrl` and drag on the skin to put an eye there.",
                "Without the key, drag an eye to move it.",
            ),
            Some(Feature::Mouth) => (
                "Hold `Ctrl` and drag from the end of a limb to open a mouth in it.",
                "Without the key, drag the lower jaw to open or close it.",
            ),
            _ => (
                "Hold `Ctrl` and drag this piece out of the body.",
                "Without the key, pull one finger aside to spread them all.",
            ),
        },
        Tool::Web => (
            "Hold `Ctrl` and draw a line on the skin.",
            "Then drag the line without the key, and a web comes out of it.",
        ),
        Tool::Muscle => (
            "Hold `Ctrl` and drag over the body to make a muscle.",
            "Without the key, drag its dots to move the ends, the diamond to bend it, and the \
             square to make it thicker.",
        ),
        Tool::Plate => (
            "Hold `Ctrl` and draw a shape on the skin, and it fills in with bone.",
            "Without the key, drag a plate down to push it under the skin, or up to pull it out.",
        ),
        Tool::String => (
            "Hold `Ctrl` and drag from a joint to a plate to tie them together.",
            "Without the key, slide the bead to set how far the plate moves.",
        ),
        Tool::Vein => (
            "Press **Grow veins** on the right to make them.",
            "Drag a vein to bend it. Click it and press `Delete` to take it off.",
        ),
        Tool::Fat if desk.stuffs => (
            "Click the creature to put guts in, or drag the ones it has to where they belong.",
            "",
        ),
        Tool::Mask if is_painting_fat(desk) => ("Paint where this fat goes.", ""),
        Tool::Mask => (
            "Paint where something special goes, like glow or escaping mist.",
            "Export turns every mask into a texture for other programs.",
        ),
        Tool::Scar => (
            "Drag over the skin for an old scar. It carves plates too.",
            "",
        ),
        Tool::Skin if desk.paints => ("Drag to paint this look on.", ""),
        Tool::Hair => match desk.hair_way {
            HairWay::Pull => (
                "Hold `Ctrl` and drag out of the skin to pull a lock of hair from it.",
                "Without the key, click a lock to pick it, then drag its dots to bend it. Choose \
                 Paint on the right to grow whole patches.",
            ),
            HairWay::Feathers => (
                "Hold `Ctrl` and drag out of a limb to pull a row of feathers along it.",
                "Without the key, drag the dots on the first and the last one. The others fan \
                 out between them.",
            ),
            HairWay::Paint => ("Drag over the skin, and hair grows wherever you go.", ""),
            HairWay::Comb => ("Drag over hair to comb it.", ""),
            HairWay::Style => ("Drag over hair to give it the look on the right.", ""),
        },
        Tool::Duplicate => (
            "Click the limb that is done.",
            "The others get all that you made \
                             on it, each at its own size.",
        ),
        Tool::Sculpt => (
            "Click a stroke and drag it over the skin. `Delete` takes it out, `Esc` goes back to \
             sculpting.",
            "",
        ),
        tool => (tool.card().hint, ""),
    };
    (desk.tool.card().label.to_owned(), now.to_owned(), more)
}

fn is_painting_fat(desk: &Desk<'_>) -> bool {
    let mask = desk.picked_mask.and_then(|at| desk.masks.get(at));
    mask.is_some_and(|mask| mask.fat.is_some())
}

pub fn ways(desk: &Desk<'_>) -> Vec<Way> {
    use With::{Click, Drag, Scroll};
    let mut ways = Vec::new();
    let mut add = |held, with, short: &str, long: &str| ways.push(way(held, with, short, long));
    let mut has_wheel = false;
    match desk.tool {
        _ if desk.sets_limits => {}
        Tool::Select => {
            add(
                SHIFT,
                Click,
                "add to the selection",
                "Click another part to select it too. Click \
                 it again to let it go.",
            );
            add(
                COMMAND,
                Drag,
                "box around parts",
                "Drag a box around the parts that you want.",
            );
        }
        Tool::Stretch => {
            let [short, long] = if desk.limb_follows {
                [
                    "only this joint",
                    "Drag a joint, and the rest of the limb stays where it is.",
                ]
            } else {
                [
                    "bring the limb",
                    "Drag a joint, and the rest of the limb comes along.",
                ]
            };
            add(COMMAND, Drag, short, long);
        }
        Tool::Grow if desk.growth == Growth::Draw => add(
            COMMAND,
            Drag,
            "draw a new limb",
            "Draw out of the body, and a limb grows along your line. Zigzag across a leg to wind \
             around it.",
        ),
        Tool::Grow => add(
            COMMAND,
            Drag,
            "pull out a new limb",
            "Drag out of the body to pull a new limb from it, or from the end of a limb to make \
             it longer. `Space` leaves a joint on the way.",
        ),
        Tool::Fan => {
            let [short, long] = match desk.feature {
                Some(Feature::Eye) => ["a new eye", "Drag on the skin to put an eye there."],
                Some(Feature::Mouth) => [
                    "a new mouth",
                    "Drag from the end of a limb to open a mouth in it.",
                ],
                _ => [
                    "pull out a new piece",
                    "Drag the piece out of the body. Scroll while you pull for more bones, or to \
                     turn a claw.",
                ],
            };
            add(COMMAND, Drag, short, long);
        }
        Tool::Web => add(
            COMMAND,
            Drag,
            "draw a new line",
            "Draw a line on the skin. Then let go of the key and drag the line onto another limb \
             to hang a web there, or into the open for a fin.",
        ),
        Tool::Muscle => {
            add(
                COMMAND,
                Drag,
                "a new muscle",
                "Drag over the body to lay a muscle there. Beside \
                 the creature, drag a box around the ones you want.",
            );
            add(
                SHIFT,
                Click,
                "pick several",
                "Click another muscle to pick it too. Click it \
                 again to let it go.",
            );
        }
        Tool::Plate => add(
            COMMAND,
            Drag,
            "draw a new plate",
            "Draw a shape on the skin, and it fills in with bone.",
        ),
        Tool::String => add(
            COMMAND,
            Drag,
            "a new string",
            "Drag from a joint or a heart across plates, and they move with it.",
        ),
        Tool::Vein => add(
            COMMAND,
            Drag,
            "draw a new vein",
            "Drag over the skin to draw a vein.",
        ),
        Tool::Duplicate => add(
            SHIFT,
            Click,
            "make this one like it",
            "Click a limb to make it like the one that is done.",
        ),
        Tool::Scar => {
            has_wheel = true;
            add(
                ALT,
                Drag,
                "a fresh gash",
                "Drag over the skin to cut a fresh gash.",
            );
        }
        Tool::Mask | Tool::Skin if desk.paints => {
            has_wheel = true;
            add(ALT, Drag, "wipe it off", "Drag to wipe it off again.");
        }
        Tool::Hair => {
            has_wheel = !matches!(desk.hair_way, HairWay::Pull | HairWay::Feathers);
            if desk.hair_way == HairWay::Pull {
                add(
                    COMMAND,
                    Drag,
                    "pull a new lock",
                    "Drag out of the skin to pull a lock of hair from it.",
                );
            }
            if desk.hair_way == HairWay::Feathers {
                add(
                    COMMAND,
                    Drag,
                    "pull a new row",
                    "Drag out of a limb to pull a row of feathers along it.",
                );
            }
            if desk.hair_way != HairWay::Comb {
                add(SHIFT, Drag, "comb", "Drag over hair to comb it.");
            }
            if desk.hair_way == HairWay::Paint {
                add(ALT, Drag, "take hair off", "Drag over hair to take it off.");
            }
        }
        Tool::Sculpt if !desk.picks_strokes => {
            has_wheel = true;
            let picked = desk.brushes.picked;
            if picked != Brush::Smooth {
                add(SHIFT, Drag, "smooth", "Drag on the creature to smooth it.");
            }
            if picked == Brush::Trim {
                add(
                    ALT,
                    Drag,
                    "the other side",
                    "Drag a line, and what is on its other side \
                     comes off.",
                );
            }
            if let Some(other) = Deed::in_hand(desk.brushes).other() {
                let look = other.look();
                let long = format!("**{}** {}.", look.label, look.more);
                add(ALT, Drag, &look.label.to_lowercase(), &long);
            }
        }
        _ => {}
    }
    if has_wheel {
        let both = Modifiers {
            shift: true,
            ..COMMAND
        };
        add(
            COMMAND,
            Scroll,
            "size",
            "Scroll to make the brush bigger or smaller.",
        );
        add(
            both,
            Scroll,
            "strength",
            "Scroll to make the brush stronger or weaker.",
        );
    }
    // On the creature these do nothing of their own, so they are for the view.
    let is_free = |held, ways: &[Way]| ways.iter().all(|way| way.held != held);
    if is_free(SHIFT, &ways) {
        let long = "Drag to slide the view.";
        ways.push(way(SHIFT, Drag, "slide the view", long));
    }
    // With these a drag on the creature turns it anyway, or goes on with the brush.
    let has_no_turn = matches!(desk.tool, Tool::Sculpt | Tool::Fuse);
    if is_free(ALT, &ways) && !has_no_turn {
        let long = "Drag to turn the view, also from on the creature.";
        ways.push(way(ALT, Drag, "turn the view", long));
    }
    for way in &mut ways {
        way.caps = caps(desk.keymap, way.held);
    }
    ways
}

#[cfg(test)]
mod tests {
    use flesh_kernel::FatKind;

    use super::*;
    use crate::{
        app::{self, App},
        desk::Action,
        shelf::Creature,
    };

    fn arm() -> App {
        let creature = Creature::demo();
        let camera = app::first_view(&creature.studio, false);
        let mut app = app::start_in(None, creature, camera, true);
        app.act(Action::GoBack);
        app
    }

    #[test]
    fn a_text_falls_into_its_pieces() {
        let text = "**Grow** it with `Ctrl`, now";
        let all = [
            (Style::Strong, "Grow"),
            (Style::Plain, " it with "),
            (Style::Key, "Ctrl"),
            (Style::Plain, ", now"),
        ];
        assert_eq!(spans(text), all);
    }

    #[test]
    fn every_brush_says_what_it_does() {
        let mut app = arm();
        app.act(Action::Pick(Tool::Sculpt));
        let mut all = std::collections::HashSet::new();
        for deed in Deed::ROWS.iter().flatten().chain(&Deed::LAST) {
            let mut brushes = app.desk().brushes;
            brushes.picked = deed.brush;
            brushes.set_strength(deed.signed(brushes.strength()));
            app.act(Action::Sculpt(brushes));
            let help = help(&app.desk());
            assert!(all.insert(help.now.clone()) || deed.is_other, "{help:?}");
        }
    }

    #[test]
    fn a_held_key_says_what_it_does() {
        let mut app = arm();
        app.act(Action::Pick(Tool::Grow));
        let was = help(&app.desk());
        app.act(Action::Latch(COMMAND));
        let is = help(&app.desk());
        assert!(!was.is_held && is.is_held);
        assert!(is.now.contains("new limb"), "{is:?}");
        app.act(Action::Pick(Tool::Cut));
        app.act(Action::Latch(COMMAND));
        assert!(help(&app.desk()).now.contains("changes nothing"));
    }

    #[test]
    fn guts_and_painted_fat_say_what_they_do() {
        let mut app = arm();
        app.act(Action::Pick(Tool::Fat));
        let build = help(&app.desk()).now;
        app.act(Action::Stuff(true));
        let guts = help(&app.desk()).now;
        assert!(guts != build && guts.contains("guts"), "{guts}");
        let kind = FatKind {
            thick: 0.5,
            loose: 0.5,
            hang: 0.0,
            lumps: 0.0,
        };
        app.act(Action::AddFat("Soft".to_owned(), kind));
        let fat = help(&app.desk()).now;
        assert!(fat.contains("this fat"), "{fat}");
    }
}
