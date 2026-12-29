//! Everything that the app can do, as one list.
//!
//! The search and the keys both come from it, so a command that is in here can be found and
//! has its shortcut shown. What a tool lets you set gets in by itself from
//! [`settings`](crate::settings), and a new [`Tool`] does too. Anything else needs a line in
//! [`all`]. Two commands must not have the same keys, which a test checks.

use flesh_creature::Clay;
use flesh_kernel::CAPTURED;

use crate::{
    Face, Kind, Tab, Tool,
    desk::{Action, Desk, Saved, Timeline, command},
    expressions,
    hand::{Key, Modifiers},
    page,
    settings::{self, Press, Setting},
    shelf,
};

#[derive(Clone)]
pub struct Command {
    pub label: String,
    /// What it does, in a sentence.
    pub more: String,
    /// What else someone may call it, with commas between. Ours are in `help/find.txt`.
    pub(crate) words: String,
    pub keys: Vec<Keys>,
    /// Whether it is a switch that is on, or the one that is picked.
    pub is_on: bool,
    /// Why it cannot be done right now, if it cannot.
    pub why_not: Option<&'static str>,
    pub run: Vec<Action>,
    /// What to bring in sight after that.
    pub shows: Option<Sight>,
    /// Where it is along the top, and which part of that menu it is in. What the panel on the
    /// right shows is in none.
    menu: Option<(Menu, usize)>,
}

/// The menus along the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    Tools,
    Pose,
    View,
    Help,
}

impl Menu {
    pub const ALL: [Self; 6] = [
        Self::File,
        Self::Edit,
        Self::Tools,
        Self::Pose,
        Self::View,
        Self::Help,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Edit => "Edit",
            Self::Tools => "Tools",
            Self::Pose => "Pose",
            Self::View => "View",
            Self::Help => "Help",
        }
    }

    /// What is in it right now, in the parts that lines go between.
    pub fn parts(self, desk: &Desk<'_>) -> Vec<Vec<Command>> {
        let mut parts: Vec<(usize, Vec<Command>)> = Vec::new();
        for command in all(desk) {
            let Some((_, part)) = command.menu.filter(|(menu, _)| *menu == self) else {
                continue;
            };
            match parts.iter_mut().find(|(own, _)| *own == part) {
                Some((_, commands)) => commands.push(command),
                None => parts.push((part, vec![command])),
            }
        }
        parts.sort_by_key(|(part, _)| *part);
        parts.into_iter().map(|(_, commands)| commands).collect()
    }
}

/// Something on the screen, and not about the creature.
#[derive(Clone, Debug, PartialEq)]
pub enum Sight {
    /// The panel on the right.
    Settings,
    /// One of the settings there, such as "Sculpt: Size".
    Setting(String),
    About,
}

impl Command {
    fn new(label: impl Into<String>, more: impl Into<String>, act: Action) -> Self {
        Self {
            label: label.into(),
            more: more.into(),
            words: String::new(),
            keys: Vec::new(),
            is_on: false,
            why_not: None,
            run: vec![act],
            shows: None,
            menu: None,
        }
    }

    fn under(self, menu: Menu, part: usize) -> Self {
        let menu = Some((menu, part));
        Self { menu, ..self }
    }

    /// Where it is when the whole list shows: its place, and the title there.
    pub(crate) fn heading(&self) -> (usize, String) {
        let group = self.label.split_once(": ").map(|(group, _)| group);
        match (self.menu, group) {
            (Some((Menu::Tools, tab)), _) => {
                let tab = Tab::ALL[tab.min(Tab::ALL.len() - 1)];
                (tab as usize, format!("Tools: {}", tab.label()))
            }
            (None, Some("Sculpt")) => (10, "Sculpt".to_owned()),
            // With the menu of that name.
            (None, Some("Pose")) => (12, Menu::Pose.label().to_owned()),
            (Some((menu, _)), _) => {
                let place = match menu {
                    Menu::Edit => 11,
                    Menu::Pose => 12,
                    Menu::View => 13,
                    _ => 14 + menu as usize,
                };
                (place, menu.label().to_owned())
            }
            (None, Some(group)) => (30, group.to_owned()),
            (None, None) => (40, "Parts".to_owned()),
        }
    }

    /// Its name without what the title above it says already.
    pub fn name(&self, title: Option<&str>) -> &str {
        let label = self.label.strip_prefix("Tool: ").unwrap_or(&self.label);
        let own = title.and_then(|title| label.strip_prefix(title)?.strip_prefix(": "));
        own.unwrap_or(label)
    }

    fn words(self, words: impl Into<String>) -> Self {
        let words = words.into();
        Self { words, ..self }
    }

    fn keys(self, keys: impl IntoIterator<Item = Keys>) -> Self {
        let keys = keys.into_iter().collect();
        Self { keys, ..self }
    }

    pub fn on(self, is_on: bool) -> Self {
        Self { is_on, ..self }
    }

    fn unless(self, is_blocked: bool, why: &'static str) -> Self {
        Self {
            why_not: is_blocked.then_some(why),
            ..self
        }
    }

    /// Whether this is what the key does.
    pub fn answers_to(&self, key: &Key, held: Modifiers) -> bool {
        self.keys.iter().any(|keys| keys.are(key, held))
    }

    /// Whether it also works while something is held or dragged.
    pub fn works_in_hand(&self) -> bool {
        matches!(self.run[..], [Action::Resize(_)])
    }
}

/// A key, and what to hold down with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    /// Ctrl or Cmd.
    has_command: bool,
    has_shift: bool,
    key: Key,
}

fn plain(key: impl Into<String>) -> Keys {
    Keys {
        has_command: false,
        has_shift: false,
        key: Key::Character(key.into()),
    }
}

fn bare(key: Key) -> Keys {
    Keys {
        key,
        ..plain(String::new())
    }
}

fn with_command(key: &str) -> Keys {
    Keys {
        has_command: true,
        ..plain(key)
    }
}

fn with_both(key: &str) -> Keys {
    Keys {
        has_shift: true,
        ..with_command(key)
    }
}

impl Keys {
    fn are(&self, key: &Key, held: Modifiers) -> bool {
        let has_command = held.control_key() || held.super_key();
        // Without Ctrl or Cmd, capitals do the same as small letters.
        let has_shift = held.shift_key() && has_command;
        let is_key = match (&self.key, key) {
            (Key::Character(own), Key::Character(key)) => own.eq_ignore_ascii_case(key),
            (own, key) => own == key,
        };
        is_key && (self.has_command, self.has_shift) == (has_command, has_shift)
    }

    pub fn label(&self) -> String {
        let key = match &self.key {
            Key::Character(key) => key.to_uppercase(),
            Key::Enter => "Enter".to_owned(),
            Key::Escape => "Esc".to_owned(),
            Key::Space => "Space".to_owned(),
            Key::Delete => "Delete".to_owned(),
            Key::Backspace => "Backspace".to_owned(),
            Key::PageUp => "Page Up".to_owned(),
            Key::PageDown => "Page Down".to_owned(),
            Key::F1 => "F1".to_owned(),
        };
        let held = [(self.has_command, command()), (self.has_shift, "Shift")];
        let held = held.iter().filter(|(is_held, _)| *is_held);
        held.map(|(_, name)| format!("{name}+")).collect::<String>() + &key
    }
}

/// The key for a moment that sucks.
const MARK: &str = "t";

/// Whether this key marks a moment, which works whatever else is going on.
pub fn marks(key: &Key, held: Modifiers) -> bool {
    plain(MARK).are(key, held)
}

/// What a drag does while a key is down. For pens, which have no wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Slides the view. Together with [`Zoom`](Self::Zoom) it turns.
    Slide,
    Zoom,
    /// Sizes the brush sideways, and makes it stronger or weaker up and down.
    Tune,
}

/// The keys for those.
const HOLDS: [(&str, Hold); 3] = [("v", Hold::Slide), ("z", Hold::Zoom), ("c", Hold::Tune)];

/// What this key does for as long as it is down.
pub fn hold(key: &Key, held: Modifiers) -> Option<Hold> {
    let own = HOLDS.iter().find(|(own, _)| plain(*own).are(key, held));
    own.map(|(_, hold)| *hold)
}

/// What opens the search, and closes it again. The first one is shown.
pub fn search_keys() -> [Keys; 2] {
    [with_command("k"), with_both("p")]
}

pub fn opens_search(key: &Key, held: Modifiers) -> bool {
    search_keys().iter().any(|keys| keys.are(key, held))
}

/// All commands for what is on the table right now.
pub fn all(desk: &Desk<'_>) -> Vec<Command> {
    let mut list = files(desk);
    if desk.choices.is_some() {
        // There may be no creature yet.
        return list;
    }
    list.extend(desk.tools().map(|tool| pick(desk, tool)));
    list.extend(edits(desk));
    list.extend(views(desk));
    list.extend(plugged(desk));
    // Before the settings of all tools, because it is what the artist has in hand.
    list.extend(joints_and_masks(desk));
    list.extend(expressions(desk));
    for group in settings::groups(desk) {
        add(&mut list, &group.title, &[], group.settings);
    }
    if desk.picks_strokes && !desk.has_stroke {
        let fresh = [Action::Pick(Tool::Sculpt)];
        add(&mut list, "Sculpt", &fresh, settings::brushes(desk));
    }
    for tool in desk.tools().filter(|tool| *tool != desk.tool) {
        let settings = settings::tool(desk, tool);
        add(
            &mut list,
            tool.card().label,
            &[Action::Pick(tool)],
            settings,
        );
    }
    add_missing(&mut list);
    list
}

fn files(desk: &Desk<'_>) -> Vec<Command> {
    let is_demo = desk.saved == Saved::Never;
    let mut list = vec![
        Command::new(
            "New creature",
            "Starts from a torso",
            Action::New(Clay::Torso),
        )
        .under(Menu::File, 0)
        .keys([with_command("n")]),
        Command::new(
            "New from a ball of clay",
            "Starts from a lump, to find the body in it",
            Action::New(Clay::Ball),
        )
        .under(Menu::File, 0),
        Command::new(
            "Open a file",
            "Finds a creature on your disk",
            Action::Browse,
        )
        .under(Menu::File, 0),
        Command::new(
            "Try the sample arm",
            "Something to bend and sculpt on",
            Action::Demo,
        )
        .under(Menu::File, 0),
        Command {
            run: Vec::new(),
            shows: Some(Sight::About),
            ..Command::new(
                "About Flesh Carver",
                "Its version, license and source",
                Action::Undo,
            )
        }
        .under(Menu::Help, 0),
        Command::new(
            "Record what I do",
            "Writes down every move, with a copy of the creature, to show Claude what is wrong",
            Action::Record(desk.records.is_none()),
        )
        .under(Menu::Help, 1)
        .keys([with_both("r")])
        .on(desk.records.is_some()),
        Command::new(
            "This sucks",
            "Marks this moment in the recording. Press it again to say why",
            Action::Mark,
        )
        .under(Menu::Help, 1)
        .keys([plain(MARK)]),
        Command::new("Quit", "Asks first if something is not saved", Action::Quit)
            .under(Menu::File, 3)
            .keys([with_command("q")]),
    ];
    if let Some(choices) = desk.choices {
        list.extend(choices.iter().map(|path| {
            let label = format!("Open {}", shelf::name(path));
            Command::new(label, "Carries on with it", Action::Open(path.clone()))
        }));
        return list;
    }
    let why = "The demo arm cannot be saved";
    list.extend([
        Command::new(
            "Creatures",
            "Start a new one or open another",
            Action::Choose,
        )
        .under(Menu::File, 0)
        .keys([with_command("o")]),
        Command::new("Save", "Keeps the creature as it is now", Action::Save)
            .under(Menu::File, 1)
            .keys([with_command("s")])
            .unless(is_demo, why),
        Command::new("Save as", "Carries on under another name", Action::SaveAs)
            .under(Menu::File, 1)
            .keys([with_both("s")])
            .unless(is_demo, why),
        Command::new(
            "Keep as prefab",
            "The whole creature, to start others from",
            Action::KeepBody,
        )
        .under(Menu::File, 1),
        Command::new(
            "Export whole creature",
            "Quads and bones in one file, for Blender and game engines",
            Action::AskToExport {
                in_layers: false,
                for_unreal: false,
            },
        )
        .under(Menu::File, 2),
        Command::new(
            "Send to Unreal",
            "Straight into the level that is open there, and again to update it",
            Action::SendToUnreal,
        )
        .under(Menu::File, 2),
        Command::new(
            "Send to another Unreal project",
            "Asks which one, and remembers it",
            Action::SendElsewhere,
        )
        .under(Menu::File, 2),
        Command::new(
            "Send to new Unreal project",
            "Makes the project and opens it, with the creature in it",
            Action::SendToNew,
        )
        .under(Menu::File, 2),
        Command::new(
            "Export for Unreal",
            "One file to drop into Unreal, with nothing to set",
            Action::AskToExport {
                in_layers: false,
                for_unreal: true,
            },
        )
        .under(Menu::File, 2),
        Command::new(
            "Export bones and flesh apart",
            "Two files on the same skeleton",
            Action::AskToExport {
                in_layers: true,
                for_unreal: false,
            },
        )
        .under(Menu::File, 2),
        Command::new(
            "Export for resin printing",
            "One closed solid, posed as it is now, with everything that shows",
            Action::AskToPrint,
        )
        .under(Menu::File, 2),
    ]);
    list
}

fn pick(desk: &Desk<'_>, tool: Tool) -> Command {
    let card = tool.card();
    let label = format!("Tool: {}", card.label);
    let plugged = desk
        .plugged
        .iter()
        .find(|p| p.tool.map(Tool::Plug) == Some(tool));
    let from = plugged.map_or(String::new(), |p| format!(" From {}.", p.from));
    let words = plugged.map_or("", |p| &p.words);
    let more = page::purpose(tool) + &from;
    Command::new(label, more, Action::Pick(tool))
        .under(Menu::Tools, tool.tab() as usize)
        .on(tool == desk.tool)
        .words(format!("{} {words}", tool.tab().label()))
        .keys(tool.key().map(plain))
}

fn edits(desk: &Desk<'_>) -> Vec<Command> {
    vec![
        Command::new("Undo", "Takes the last change back", Action::Undo)
            .under(Menu::Edit, 0)
            .keys([with_command("z")])
            .unless(!desk.can_undo, "There is nothing to undo"),
        Command::new("Redo", "Does it again after all", Action::Redo)
            .under(Menu::Edit, 0)
            .keys([with_both("z"), with_command("y")])
            .unless(!desk.can_redo, "There is nothing to redo"),
        Command::new("Delete", "Takes out what is selected", Action::Delete)
            .under(Menu::Edit, 1)
            .keys([bare(Key::Delete), bare(Key::Backspace)]),
        Command::new("Select nothing", "Lets go of everything", Action::Deselect)
            .under(Menu::Edit, 1)
            .keys([bare(Key::Escape)]),
        Command::new(
            "Mirror",
            "Does the same on both sides of the body",
            Action::Mirror(!desk.is_mirrored),
        )
        .under(Menu::Edit, 2)
        .keys([plain("m")])
        .on(desk.is_mirrored)
        .unless(!desk.can_mirror, "The demo arm has only one side"),
        Command::new(
            "Wider",
            "The brush, or the selected joint",
            Action::Resize(1.0 / 0.9),
        )
        .under(Menu::Edit, 3)
        .keys([plain("]")]),
        Command::new(
            "Narrower",
            "The brush, or the selected joint",
            Action::Resize(0.9),
        )
        .under(Menu::Edit, 3)
        .keys([plain("[")]),
    ]
}

/// What plugins bring along, in a part of its own at the end of the menu.
fn plugged(desk: &Desk<'_>) -> Vec<Command> {
    let open = desk.open_plug.map(|plugged| &plugged.id);
    let command = |one: &crate::plugged::Plugged| {
        let more = format!("{}. From {}.", one.more, one.from);
        Command::new(&*one.label, more, Action::PickPlug(one.id.clone()))
            .words(&*one.words)
            .on(open == Some(&one.id))
            .under(Menu::Tools, 99)
    };
    let commands = desk
        .plugged
        .iter()
        .filter(|one| one.tool.is_none() && one.drives.is_none());
    commands.map(command).collect()
}

fn views(desk: &Desk<'_>) -> Vec<Command> {
    let faces = [
        (Face::Front, "front"),
        (Face::Back, "back"),
        (Face::Left, "left"),
        (Face::Right, "right"),
        (Face::Top, "top"),
        (Face::Under, "bottom"),
    ];
    let mut list = vec![
        Command::new(
            "Show the whole creature",
            "Goes back to the first view",
            Action::ResetView,
        )
        .under(Menu::View, 0)
        .keys([plain("r")]),
        Command::new(
            "Step back, or in again",
            "Out to the whole creature, and back to the same spot",
            Action::Step,
        )
        .under(Menu::View, 0)
        .keys([bare(Key::Space)])
        .unless(
            !desk.is_close && !desk.can_step_in,
            "Come close to a spot first",
        ),
        Command::new(
            "Last view",
            "Goes back to where you looked from before",
            Action::LookBack,
        )
        .under(Menu::View, 0)
        .keys([plain(",")])
        .unless(!desk.can_look_back, "You have not turned the view yet"),
        Command::new(
            "Show bones",
            "Or hide them",
            Action::ShowBones(!desk.show_bones),
        )
        .under(Menu::View, 2)
        .keys([plain("b")])
        .on(desk.show_bones),
        depth(desk, true),
        depth(desk, false),
        match desk.isolated.is_some() || !desk.hidden_groups.is_empty() && !desk.can_isolate {
            true => Command::new(
                "Show everything",
                "Brings back the parts that are hidden",
                Action::ShowAll,
            ),
            false => Command::new(
                "Hide the rest",
                "Leaves only the limbs that are selected, to work on those",
                Action::Isolate,
            )
            .unless(!desk.can_isolate, "Pick a limb with Select first"),
        }
        .under(Menu::View, 2)
        .keys([plain("o")]),
        Command::new(
            "Show ground",
            "Or hide it",
            Action::ShowGround(!desk.shows_ground),
        )
        .under(Menu::View, 2)
        .keys([plain("g")])
        .on(desk.shows_ground),
        Command::new(
            "Help on this tool",
            "How it is done, step by step, and tricks you may not know",
            Action::OpenHelp(!desk.has_help_open),
        )
        .under(Menu::View, 2)
        .keys([bare(Key::F1)])
        .on(desk.has_help_open),
        Command::new(
            "Show hints",
            "The text at the bottom, with what the tool does and what each key changes",
            Action::ShowHelp(!desk.shows_help),
        )
        .under(Menu::View, 2)
        .on(desk.shows_help),
        Command::new(
            "Put the ground under the creature",
            "Level, and right under it as it stands now",
            Action::FloorToFeet,
        )
        .under(Menu::View, 2),
        Command::new(
            "Park the light",
            "It stays where it is while you turn the view, or follows you again",
            Action::ParkLight(desk.parked.is_none()),
        )
        .under(Menu::View, 3)
        .keys([plain("l")])
        .on(desk.parked.is_some()),
        Command::new(
            "Move the light",
            "Hold the keys and move the mouse. From here, click when it is right",
            Action::MoveLight,
        )
        .under(Menu::View, 3)
        .keys([with_command("l")]),
        Command {
            run: Vec::new(),
            shows: Some(Sight::Settings),
            ..Command::new(
                "Show settings",
                "The panel on the right, for the tool in hand and what is selected",
                Action::Undo,
            )
        }
        .under(Menu::View, 2),
        Command::new(
            "Play",
            "Moves between rest and this pose, or stops",
            Action::Play,
        )
        .under(Menu::Pose, 0)
        .keys([plain("p")])
        .on(desk.is_playing)
        .unless(!desk.can_play, "Move a limb with Pose first"),
        Command::new("Relax", "Lets everything go back to rest", Action::Relax)
            .under(Menu::Pose, 0)
            .unless(!desk.is_posed, "It is at rest"),
        Command::new(
            "Look at me",
            "Turns all eyes to where you are looking from",
            Action::LookAtMe,
        )
        .under(Menu::Pose, 0)
        .unless(!desk.has_gaze, "Give it an eye first"),
    ];
    if desk.can_animate {
        list.push(
            Command::new(
                "Animate",
                "Opens the timeline, to make the creature move from key pose to key pose",
                Action::Animate(desk.timeline.is_none()),
            )
            .under(Menu::Pose, 0)
            .keys([plain("n")])
            .on(desk.timeline.is_some()),
        );
    }
    if let Some(timeline) = &desk.timeline {
        list.extend(moves(timeline));
    }
    list.extend(faces.map(|(face, side)| {
        let label = format!("Look from the {side}");
        Command::new(label, "Of the creature", Action::Face(face)).under(Menu::View, 1)
    }));
    list
}

/// What can be done on the timeline.
fn moves(timeline: &Timeline) -> Vec<Command> {
    let mut list = vec![
        Command::new(
            "Move: Set a key here",
            "Keeps how the creature stands at this frame. Posing it does that too",
            Action::SetKey,
        )
        .keys([plain("i")]),
        Command::new(
            "Move: Blink here",
            "Shuts all eyes at this frame and opens them again right after",
            Action::Blink,
        ),
        Command::new(
            match timeline.shows_weight {
                true => "Move: Hide the weight",
                false => "Move: Show the weight",
            },
            "Where the weight is, and a ghost where it wants the body to go",
            Action::ShowWeight(!timeline.shows_weight),
        ),
        Command::new(
            "Move: Go where the weight wants",
            "Puts the keys where the ghost is. Undo brings them back",
            Action::TakeWeight,
        ),
        Command::new(
            "Move: Next key",
            "Goes to the next key pose",
            Action::GoToKey { forward: true },
        )
        .keys([plain(".")]),
        Command::new(
            "Move: Last key",
            "Goes to the key pose before this one",
            Action::GoToKey { forward: false },
        ),
        Command::new("Move: New", "Starts another move", Action::NewMove),
        Command::new(
            "Move: Loop",
            "Goes on from its start when it is over",
            Action::LoopMove(!timeline.loops),
        )
        .on(timeline.loops),
        Command::new("Move: Delete", "Takes this move out", Action::DeleteMove),
    ];
    let others = timeline.names.iter().filter(|name| **name != timeline.name);
    list.extend(others.map(|name| {
        let label = format!("Move: Show {name}");
        Command::new(
            label,
            "Puts it on the timeline",
            Action::PickMove(name.to_string()),
        )
    }));
    let shown = list.into_iter();
    shown.map(|command| command.under(Menu::Pose, 1)).collect()
}

/// What the panel on the right draws in its own way, so that it is not in its list.
fn joints_and_masks(desk: &Desk<'_>) -> Vec<Command> {
    let mut list = Vec::new();
    if let Some(turning) = desk.turning {
        let is_locked = turning == Kind::Locked;
        let kind = if is_locked { Kind::Free } else { Kind::Locked };
        let more = "Both sides of it move as one piece";
        list.push(Command::new("This joint: Locked", more, Action::Turning(kind)).on(is_locked));
    }
    if let Some(is_locked) = desk.is_group_locked {
        let more = "Makes one solid piece of these joints, like a hip or a shoulder";
        let act = Action::LockGroup(!is_locked);
        list.push(Command::new("These parts: Lock together", more, act).on(is_locked));
    }
    let mut mask = |label: String, more, act| {
        let mut command = Command::new(label, more, act);
        if desk.tool != Tool::Mask {
            command.run.insert(0, Action::Pick(Tool::Mask));
        }
        list.push(command);
    };
    let more = "Each one becomes a texture of its own";
    mask("Mask: New mask".to_owned(), more, Action::AddMask);
    let more = "Paint what keeps its shape when the creature moves, like a scale";
    mask("Mask: Solid clay".to_owned(), more, Action::PickSolid);
    for (i, label) in desk.masks.iter().enumerate() {
        if label.is_solid() {
            continue;
        }
        let more = "Paint on this one";
        mask(
            format!("Mask: Paint {}", label.name),
            more,
            Action::PickMask(i),
        );
    }
    list
}

/// Adds what the panel on the right shows. `first` is what has to happen before.
/// The expressions that face capture knows and the creature does not have yet.
fn expressions(desk: &Desk<'_>) -> Vec<Command> {
    if !desk.can_express || desk.shaped.is_some() {
        return Vec::new();
    }
    let known = CAPTURED.iter().map(|(name, _, what)| (*name, *what));
    let is_free = |name: &str| !desk.expressions.iter().any(|(own, _)| **own == *name);
    let new = known.filter(|(name, _)| is_free(name)).map(|(name, what)| {
        let label = format!("New expression: {}", expressions::label(name));
        let more = format!("{what}. Then drag the face to show how");
        let act = Action::NewExpression(name.to_owned());
        Command::new(label, more, act)
    });
    new.collect()
}

fn add(list: &mut Vec<Command>, title: &str, first: &[Action], settings: Vec<Setting>) {
    let with = |mut command: Command| {
        command.label = format!("{title}: {}", command.label);
        command.run.splice(0..0, first.iter().cloned());
        command
    };
    for setting in settings {
        match setting {
            Setting::Slide(slide) => {
                for more in slide.menu {
                    let mut command = press(more);
                    command.label = format!("{} {}", command.label, slide.label);
                    list.push(with(command));
                }
                list.push(with(Command {
                    run: Vec::new(),
                    shows: Some(Sight::Setting(format!("{title}: {}", slide.label))),
                    ..Command::new(slide.label, slide.more, Action::Undo)
                }));
            }
            Setting::Switch {
                label,
                more,
                is_on,
                act,
            } => list.push(with(Command::new(label, more, act(!is_on)).on(is_on))),
            Setting::Choice { label, options } => {
                for option in options {
                    // What is picked for a tool that is not in hand does nothing yet.
                    let is_on = option.is_on && first.is_empty();
                    list.push(with(press(option).words(label).on(is_on)));
                }
            }
            Setting::Pairs { label, rows } => {
                for option in rows.into_iter().flatten() {
                    let is_on = option.is_on && first.is_empty();
                    list.push(with(press(option).words(label).on(is_on)));
                }
            }
            Setting::Text { label, more, .. } => list.push(with(Command {
                run: Vec::new(),
                shows: Some(Sight::Setting(format!("{title}: {label}"))),
                ..Command::new(label, more, Action::Undo)
            })),
            Setting::Buttons(buttons) => {
                for button in buttons {
                    // Some have a command that is always there, such as Play.
                    let is_known = |command: &Command| command.run == [button.act.clone()];
                    if !list.iter().any(is_known) {
                        list.push(with(press(button)));
                    }
                }
            }
            Setting::Colors { colors, .. } => {
                for (label, _) in colors {
                    let command = Command {
                        run: Vec::new(),
                        shows: Some(Sight::Setting(format!("{title}: {label}"))),
                        ..Command::new(label, "", Action::Undo)
                    };
                    list.push(with(command));
                }
            }
            Setting::Hint(_) | Setting::Heading(..) | Setting::Own(_) => {}
        }
    }
}

/// Goes one step further into the body, or out of it.
fn depth(desk: &Desk<'_>, inward: bool) -> Command {
    let (label, key, why_not) = if inward {
        (
            "Go one deeper",
            Key::PageDown,
            "The rig is as deep as it goes",
        )
    } else {
        ("Go one out", Key::PageUp, "All of the creature shows")
    };
    let next = desk.depth.next(inward);
    let to = next.unwrap_or(desk.depth);
    Command::new(label, to.hint(), Action::Depth(to))
        .under(Menu::View, 2)
        .keys([bare(key)])
        .unless(next.is_none(), why_not)
}

fn press(press: Press) -> Command {
    Command {
        why_not: press.why_not,
        ..Command::new(press.label, press.more, press.act).on(press.is_on)
    }
}

/// What only shows once something is selected. Someone who looks for it finds out what to
/// click first. The name is the one that the setting has, then what it does.
const NEEDS: [(&str, &str, &str); 18] = [
    (
        "Thickness",
        "How thick the limb is at a joint",
        "Click a joint first",
    ),
    (
        "Tone",
        "How tense the muscles around a joint are",
        "Click a joint with Pose first",
    ),
    (
        "Locked",
        "The joint stays as it is while the rest moves",
        "Click a joint first",
    ),
    (
        "Lock together",
        "Makes one solid piece of several joints, like a hip or a shoulder",
        "Shift-click several joints first",
    ),
    (
        "Set limits",
        "How far a joint may bend, turn and twist",
        "Click a joint first",
    ),
    (
        "Pinned",
        "The joint stays where it is while you pose the rest",
        "Click a joint with Pose first",
    ),
    (
        "Secondary bone",
        "Shapes the flesh, but is left out of the exported skeleton",
        "Click a joint first",
    ),
    (
        "Whole limb",
        "Selects every joint of the limb",
        "Click a joint first",
    ),
    (
        "Link",
        "What you sculpt on one of these limbs shows on all of them",
        "Click a limb with Select first",
    ),
    (
        "Split in two",
        "Makes a fork, with two limbs from here on",
        "Click a joint in a limb first",
    ),
    (
        "Row",
        "Repeats a part in a line, like spikes on a back",
        "Click a plate or a limb first",
    ),
    (
        "Copy to other side",
        "Makes the same part for the left or the right",
        "Turn Mirror off and click a part first",
    ),
    (
        "Keep as piece",
        "Saves the limb so that you can put it on any creature",
        "Click a limb first",
    ),
    (
        "Copy to the rest",
        "Gives the other fingers, toes or spines the same shape",
        "Click a finger, toe or spine first",
    ),
    (
        "Join",
        "Makes one plate of two",
        "Shift-click two plates first",
    ),
    (
        "Quarter turn",
        "Turns the muscle by 90 degrees",
        "Click a muscle first",
    ),
    (
        "Swap ends",
        "The muscle starts where it ended",
        "Click a muscle first",
    ),
    (
        "Skin over it",
        "Whether skin covers the plate",
        "Click a plate first",
    ),
];

fn add_missing(list: &mut Vec<Command>) {
    for (name, more, why) in NEEDS {
        let is_there = |command: &Command| {
            let label = command.label.split_once(": ");
            label.is_some_and(|(_, label)| label == name) || command.words == name
        };
        if !list.iter().any(is_there) {
            list.push(Command {
                why_not: Some(why),
                run: Vec::new(),
                ..Command::new(name, more, Action::Undo)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, tests::table};
    use crate::find::{find, has_tags};

    fn best(app: &App, text: &str) -> String {
        let list = all(&app.desk());
        let found = find(&list, text, &[]);
        found
            .first()
            .map_or(String::new(), |it| it.command.label.clone())
    }

    #[test]
    fn everything_outside_the_panel_is_in_a_menu() {
        let app = table();
        let desk = app.desk();
        let menus = Menu::ALL.map(|menu| menu.parts(&desk));
        assert!(menus.iter().all(|parts| !parts.is_empty()));
        let shown = menus.iter().flatten().flatten().count();
        let mut own = files(&desk);
        own.extend(desk.tools().map(|tool| pick(&desk, tool)));
        own.extend(edits(&desk));
        own.extend(views(&desk));
        let missing: Vec<_> = own.iter().filter(|one| one.menu.is_none()).collect();
        let missing: Vec<_> = missing.iter().map(|one| &one.label).collect();
        assert!(missing.is_empty(), "{missing:?}");
        assert_eq!(shown, own.len());
    }

    #[test]
    fn no_two_commands_have_the_same_keys() {
        let app = table();
        let list = all(&app.desk());
        let mut keys: Vec<_> = list
            .iter()
            .flat_map(|command| command.keys.iter().map(|keys| (keys, &*command.label)))
            .collect();
        let search = search_keys();
        keys.extend(search.iter().map(|keys| (keys, "the search")));
        let held = HOLDS.map(|(key, _)| plain(key));
        keys.extend(held.iter().map(|keys| (keys, "a key to hold")));
        for (i, (own, label)) in keys.iter().enumerate() {
            for (other, other_label) in &keys[..i] {
                let own = own.label();
                assert_ne!(
                    own,
                    other.label(),
                    "{label} and {other_label} both have {own}"
                );
            }
        }
    }

    #[test]
    fn no_two_commands_have_the_same_name() {
        let mut app = table();
        for tool in Tool::ALL {
            app.act(Action::Pick(tool));
            let mut labels: Vec<_> = all(&app.desk()).into_iter().map(|it| it.label).collect();
            labels.sort();
            let twin = labels.windows(2).find(|pair| pair[0] == pair[1]);
            assert_eq!(twin, None, "with {tool:?} in hand");
        }
    }

    #[test]
    fn the_brushes_are_there_whatever_is_in_hand() {
        let mut app = table();
        for tool in Tool::ALL {
            app.act(Action::Pick(tool));
            assert_eq!(best(&app, "clay"), "Sculpt: Clay", "with {tool:?} in hand");
        }
        app.act(Action::Pick(Tool::Sculpt));
        app.act(Action::PickStrokes(true));
        assert_eq!(best(&app, "clay"), "Sculpt: Clay");
    }

    #[test]
    fn the_name_of_a_tab_finds_all_of_its_tools() {
        let app = table();
        let list = all(&app.desk());
        for tab in Tab::ALL {
            let found = find(&list, tab.label(), &[]);
            let tools: Vec<_> = Tool::ALL.into_iter().filter(|it| it.tab() == tab).collect();
            assert!(!tools.is_empty(), "{tab:?} is empty");
            for tool in tools {
                let action = Action::Pick(tool);
                let has_it = found.iter().any(|it| it.command.run == [action.clone()]);
                assert!(has_it, "{tool:?} in {tab:?}");
            }
        }
    }

    #[test]
    fn other_words_find_it_too() {
        let app = table();
        for (text, label) in [
            ("undo", "Undo"),
            ("symmetry", "Mirror"),
            ("grid", "Show ground"),
            ("sun", "Park the light"),
            ("rotate sun", "Move the light"),
            ("claw", "Tool: Pieces"),
            ("muslce", "Tool: Muscle"),
            ("scluptor", "Tool: Sculpt"),
            ("smoooth", "Sculpt: Smooth"),
            ("symetry", "Mirror"),
            ("exprot", "Export whole creature"),
            ("get rid of the skeleton thingy", "Show bones"),
            ("how do I make it fatter", "Tool: Fat"),
            ("export fbx", "Export whole creature"),
            ("lock hip", "Lock together"),
            ("constrain", "Set limits"),
            ("ncr", "New creature"),
        ] {
            assert_eq!(best(&app, text), label, "for {text:?}");
        }
        assert_eq!(best(&app, "xylophone"), "");
    }

    #[test]
    fn a_brush_from_the_search_comes_with_its_tool() {
        let mut app = table();
        app.act(Action::Pick(Tool::Pose));
        let list = all(&app.desk());
        let crease = find(&list, "crease", &[])[0].command.run.clone();
        for action in crease {
            app.act(action);
        }
        let desk = app.desk();
        assert_eq!(desk.tool, Tool::Sculpt);
        assert_eq!(desk.brushes.picked, flesh_kernel::Brush::Crease);
    }

    #[test]
    fn keys_do_what_their_command_says() {
        let mut app = table();
        app.key(Key::Character("s".into()));
        assert_eq!(app.desk().tool, Tool::Sculpt);
        let was_mirrored = app.desk().is_mirrored;
        app.key(Key::Character("M".into()));
        assert_ne!(app.desk().is_mirrored, was_mirrored);
        app.set_modifiers(Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        });
        app.key(Key::Character("P".into()));
        assert!(app.searches());
    }

    #[test]
    fn what_was_used_last_comes_first() {
        let app = table();
        let list = all(&app.desk());
        let recent = ["Relax", "Show ground"].map(str::to_owned);
        assert_eq!(find(&list, "", &recent)[0].command.label, "Show ground");
    }

    /// The commands with nothing on the table, and with the arm there and each tool in hand.
    fn everything() -> Vec<Command> {
        let mut app = table();
        let mut list = all(&app.desk());
        app.act(Action::Demo);
        for tool in Tool::ALL {
            app.act(Action::Pick(tool));
            for command in all(&app.desk()) {
                if !list.iter().any(|it| it.label == command.label) {
                    list.push(command);
                }
            }
        }
        list
    }

    #[test]
    fn every_command_says_what_it_does_and_has_tags() {
        let list = everything();
        let names = |keep: fn(&Command) -> bool| -> Vec<_> {
            let missing = list.iter().filter(|command| keep(command));
            missing.map(|command| command.label.clone()).collect()
        };
        let without = names(|command| !has_tags(command));
        assert!(
            without.is_empty(),
            "add them to help/find.txt: {without:#?}"
        );
        let silent = names(|command| command.more.is_empty());
        assert!(
            silent.is_empty(),
            "these do not say what they do: {silent:#?}"
        );
    }

    /// What people typed who had not seen the tags. `FIND_REQUESTS` is a file with a request in
    /// each line, then a tab and the names that would be right, with | between them.
    #[test]
    #[ignore = "needs a file of requests"]
    fn how_often_the_right_one_is_near_the_top() {
        let text = std::fs::read_to_string(std::env::var("FIND_REQUESTS").unwrap()).unwrap();
        let shows_misses = std::env::var_os("FIND_MISSES").is_some();
        let app = table();
        let list = all(&app.desk());
        let (mut first, mut third, mut count) = (0, 0, 0);
        for line in text.lines().filter(|line| !line.is_empty()) {
            let (request, right) = line.split_once('\t').unwrap();
            let found = find(&list, request, &[]);
            let labels: Vec<&str> = found.iter().map(|it| &*it.command.label).collect();
            let place = labels
                .iter()
                .position(|label| right.split('|').any(|it| it == *label));
            count += 1;
            first += usize::from(place == Some(0));
            third += usize::from(place.is_some_and(|place| place < 3));
            if shows_misses && place.is_none_or(|place| place > 2) {
                let shown = &labels[..labels.len().min(3)];
                println!("{request:?} is {right}, at {place:?}, shows {shown:?}");
            }
        }
        println!("{count} requests, {first} came first, {third} were in the first three");
    }

    #[test]
    fn the_whole_list_has_a_title_over_each_part() {
        let app = table();
        let list = all(&app.desk());
        let found = find(&list, "", &["Show ground".to_owned()]);
        let titles: Vec<_> = found.iter().map(|it| it.title.clone().unwrap()).collect();
        assert_eq!(found[0].command.label, "Show ground");
        assert_eq!(titles[0], "Used last");
        let mut starts = titles.clone();
        starts.dedup();
        let mut once = starts.clone();
        once.sort();
        once.dedup();
        assert_eq!(starts.len(), once.len(), "{starts:?}");
        for tab in Tab::ALL {
            assert!(titles.contains(&format!("Tools: {}", tab.label())));
        }
        assert_eq!(
            found
                .iter()
                .filter(|it| it.command.label == "Show ground")
                .count(),
            1
        );
    }
}
