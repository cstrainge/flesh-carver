//! What can be set about the tool in hand and about what is selected.
//!
//! It is only a list. The panel on the right draws it, so a new setting needs a line here and
//! no layout. Leave out what does not apply right now: the panel shows what helps, not all
//! there is.

use flesh_creature::{MaskLabel, Unit};
use flesh_kernel::{
    Brush, FatKind, Finish, Floor, Gash, PaintBlend, Places, Pupil, Sac, Spread, Stamp, Tip, Veins,
    Within,
};

use crate::{
    Anatomy, BoneDial, Brushes, Deed, Dial, Drawn, Feature, Growth, HairWay, HideLook, HideZone,
    MaskBrush, MuscleKind, Pull, Stop, Studio, Tool, TurnGrip,
    app::Tunes,
    colors::Color,
    commands,
    desk::{Action, Desk},
    expressions,
    keymap::Role,
    size, sliders,
    studio::READY_FAT,
    studio::export_groups::label_of,
};

/// Settings that belong together, under a title.
pub struct Group {
    pub title: String,
    pub about: About,
    pub settings: Vec<Setting>,
}

/// What a group is about, so that a window can show one thing at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    /// The tool in hand.
    Tool,
    /// What is selected.
    Selected,
    /// The creature as a whole, and how it is shown.
    Creature,
    /// The edit layers. The window has a list of its own for them, always in sight.
    Layers,
}

pub enum Setting {
    /// What to do next.
    Hint(String),
    /// What the next ones are about, in the color that it has on the creature.
    Heading(&'static str, Color),
    Slide(Slide),
    /// One of several.
    Choice {
        label: &'static str,
        options: Vec<Press>,
    },
    /// One of several that belong together in twos.
    Pairs {
        label: &'static str,
        rows: Vec<Vec<Press>>,
    },
    Switch {
        label: &'static str,
        more: String,
        is_on: bool,
        act: fn(bool) -> Action,
    },
    /// Something to type.
    Text {
        label: &'static str,
        more: String,
        value: String,
        act: Box<dyn Fn(String) -> Action>,
    },
    Buttons(Vec<Press>),
    Colors {
        colors: Vec<(&'static str, [f32; 3])>,
        act: fn(&[[f32; 3]]) -> Action,
    },
    Own(Own),
}

/// What is not like any other setting, so that it needs a drawing of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    /// How far the selected joint turns.
    Limits,
    /// Whether it turns at all.
    Lock,
    /// Whether several are one solid piece.
    GroupLock,
    Masks,
    /// The name of a slider and the title that it goes under.
    SliderForm,
    /// A list to pick the next expression from.
    NewExpression,
    /// The name of the one that is being made.
    ExpressionName,
}

pub struct Slide {
    pub label: String,
    pub more: String,
    pub value: f32,
    pub range: [f32; 2],
    pub is_logarithmic: bool,
    /// Whether it goes in whole steps and shows which one it is at.
    pub counts: bool,
    /// Whether it is an angle, in degrees.
    pub is_angle: bool,
    /// Whether it is a length in millimeters, and with how many decimals.
    pub millimeters: Option<usize>,
    /// What stands beside its name instead of a share of its range, such as a length.
    pub says: Option<String>,
    /// What its two ends mean.
    pub ends: Option<[&'static str; 2]>,
    pub act: Box<dyn Fn(f32) -> Action>,
    /// What else can be done with it.
    pub menu: Vec<Press>,
}

/// How the label of a dial ends whose value is a length in centimeters.
const CENTIMETERS: &str = " (cm)";

/// Something to click.
pub struct Press {
    pub label: String,
    pub more: String,
    /// Whether it is the one that is picked, or a switch that is on.
    pub is_on: bool,
    /// Why it cannot be clicked, if it cannot.
    pub why_not: Option<&'static str>,
    /// The color that it has elsewhere too.
    pub color: Option<Color>,
    pub act: Action,
}

impl Press {
    pub fn new(label: impl Into<String>, more: impl Into<String>, act: Action) -> Self {
        Self {
            label: label.into(),
            more: more.into(),
            is_on: false,
            why_not: None,
            color: None,
            act,
        }
    }

    pub fn picked(self, is_on: bool) -> Self {
        Self { is_on, ..self }
    }

    pub fn unless(self, is_blocked: bool, why: &'static str) -> Self {
        Self {
            why_not: is_blocked.then_some(why),
            ..self
        }
    }
}

/// The dial for how much something swings behind the body.
pub const FLOPPY: &str = "Floppiness";
/// How far a muscle may leave the body.
pub const HANG_FREE: &str = "Hang free";

impl Slide {
    pub fn new(
        label: impl Into<String>,
        value: f32,
        range: [f32; 2],
        act: impl Fn(f32) -> Action + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            more: String::new(),
            value,
            range,
            is_logarithmic: false,
            counts: false,
            is_angle: false,
            millimeters: None,
            says: None,
            ends: None,
            act: Box::new(act),
            menu: Vec::new(),
        }
    }

    pub fn more(self, more: impl Into<String>) -> Self {
        let more = more.into();
        Self { more, ..self }
    }

    pub fn degrees(self) -> Self {
        Self {
            is_angle: true,
            ..self
        }
    }

    fn logarithmic(self) -> Self {
        Self {
            is_logarithmic: true,
            ..self
        }
    }

    /// Shows a length on the creature, in meters, in the unit and at the size that it has in
    /// the end.
    fn sized(self, meters: f32, desk: &Desk<'_>) -> Self {
        let meters = f64::from(meters) * f64::from(desk.scale);
        let unit = desk.unit.unwrap_or_else(|| Unit::fitting(meters));
        // Three digits are plenty here.
        let digits = 10_f64.powi(2 - meters.abs().max(1e-9).log10().floor() as i32);
        let says = Some(unit.show((meters * digits).round() / digits));
        Self { says, ..self }
    }

    fn between(self, low: &'static str, high: &'static str) -> Self {
        Self {
            ends: Some([low, high]),
            ..self
        }
    }

    fn dial(dial: &Dial, act: impl Fn(f32) -> Action + 'static) -> Self {
        let [low, high] = dial.range;
        if dial.label == FLOPPY {
            let more = "How much it lags behind and swings when the body moves, like a tail or an \
                 ear. You see it while you pose and in Play.";
            let slide = Self::new(&dial.label, dial.value, dial.range, act);
            return slide.between("stiff", "floppy").more(more);
        }
        if dial.label == HANG_FREE {
            let more = "Muscles stay in the body when it bends. Turn this up to let this one \
                 leave it and span straight from end to end, like the string of a bow.";
            let slide = Self::new(&dial.label, dial.value, dial.range, act);
            return slide.between("in the body", "free").more(more);
        }
        Self {
            counts: low >= 1.0 && low.fract() == 0.0 && high.fract() == 0.0,
            ..Self::new(&dial.label, dial.value, dial.range, act)
        }
    }
}

fn hint(text: impl Into<String>) -> Setting {
    Setting::Hint(text.into())
}

/// All that can be set right now: the tool first, then what is selected, then the creature.
/// The panel of a plugin's command or tool, made of what it says about its inputs.
fn plugged(desk: &Desk<'_>) -> Option<Group> {
    let one = desk.open_plug?;
    let mut settings = vec![Setting::Hint(format!("{}. From {}.", one.more, one.from))];
    settings.extend(plug_dials(one));
    if desk.is_plugin_at_work {
        let stop = Press::new("Stop", "Takes back all that it did", Action::StopPlug);
        settings.push(Setting::Buttons(vec![stop]));
    } else {
        let run = Press::new(&*one.label, &*one.more, Action::RunPlug(one.id.clone()));
        settings.push(Setting::Buttons(vec![run]));
    }
    Some(Group {
        title: format!("Plugin: {}", one.label),
        about: About::Tool,
        settings,
    })
}

fn plug_dials(one: &crate::plugged::Plugged) -> impl Iterator<Item = Setting> {
    one.dials.iter().map(|dial| {
        let (id, name) = (one.id.clone(), dial.id.clone());
        let act = move |value| Action::TurnPlugDial(id.clone(), name.clone(), value);
        Setting::Slide(Slide {
            more: dial.more.clone(),
            counts: dial.is_switch || dial.range[1] >= 20.0,
            ..Slide::new(&*dial.label, dial.value, dial.range, act)
        })
    })
}

pub fn groups(desk: &Desk<'_>) -> Vec<Group> {
    if desk.sets_limits {
        // Nothing else, so that it is clear what they are about.
        return vec![Group {
            title: "Joint limits".to_owned(),
            about: About::Selected,
            settings: vec![Setting::Own(Own::Limits)],
        }];
    }
    let mut selected = selected(desk);
    let dials = desk.dials.iter().enumerate();
    let dials = dials.map(|(i, dial)| {
        let slide = Slide::dial(dial, move |value| Action::Dial(i, value));
        let slide = match (desk.tunes, &*dial.label) {
            (Tunes::Lock, "Thickness") => slide.more("How wide the lock is at its root."),
            (Tunes::Lock, "Fill") => slide.more("How much hair is in it. None makes one hair."),
            _ => slide,
        };
        Setting::Slide(match dial.label.strip_suffix(CENTIMETERS) {
            Some(label) => Slide {
                label: label.to_owned(),
                ..slide.sized(0.01 * dial.value, desk)
            },
            None => slide,
        })
    });
    // After the first one, which says how big or how firm it is. What puts a muscle right
    // comes before them too, because there are many.
    let is_first = |setting: &&Setting| match setting {
        Setting::Slide(_) => true,
        Setting::Buttons(_) => desk.tunes == Tunes::Strap,
        _ => false,
    };
    let after = selected.iter().take_while(is_first).count();
    selected.splice(after..after, dials);
    if let Some(name) = &desk.picked_name
        && !selected.is_empty()
    {
        selected.insert(0, hint(label_of(name)));
    }
    let [shape, surface] = solid(desk, &mut selected);
    let of_tools = [
        (About::Tool, desk.tool.card().label, tool(desk, desk.tool)),
        (About::Selected, selected_title(desk), selected),
        (About::Selected, "Solid shape", shape),
        (About::Selected, "Solid surface", surface),
    ];
    let linked = release(desk).filter(|_| desk.tool == Tool::Select && desk.marks.is_empty());
    let linked = linked.map(|release| Setting::Buttons(vec![release]));
    let on_creature = [
        (
            About::Creature,
            "Linked limbs",
            linked.into_iter().collect(),
        ),
        (About::Creature, "Bones", bones(desk)),
        (About::Creature, "Ground", ground(desk)),
    ];
    let titled = |(about, title, settings): (_, &str, _)| Group {
        title: title.to_owned(),
        about,
        settings,
    };
    // A slider or an expression that is being made comes first, because everything else goes into it.
    let shaping = sliders::shaping(desk).into_iter();
    shaping
        .chain(plugged(desk))
        .chain([titled((About::Creature, "Hidden parts", hidden(desk)))])
        .chain(expressions::shaping(desk))
        // All tools work on what this says, so it must never be out of sight.
        .chain([titled((About::Creature, "Anatomy", anatomy(desk)))])
        .chain(of_tools.into_iter().map(titled))
        .chain(sliders::layers(desk))
        .chain(sliders::groups(desk))
        .chain(expressions::group(desk))
        .chain([titled((
            About::Creature,
            "Export groups",
            export_groups(desk),
        ))])
        .chain(size::group(desk))
        .chain(on_creature.into_iter().map(titled))
        .filter(|group| !group.settings.is_empty())
        .collect()
}

/// Which file the selected parts go in, and what else there is.
fn export_groups(desk: &Desk<'_>) -> Vec<Setting> {
    let mut list = Vec::new();
    let press = |(name, count): &(String, usize)| {
        let label = label_of(name);
        let parts = if *count == 1 { "part" } else { "parts" };
        match &desk.export_group {
            Some(now) => {
                let more = format!("Put this with the {count} {parts} there");
                let is_on = now.as_ref() == Some(name);
                Press::new(label, more, Action::ExportGroup(name.clone())).picked(is_on)
            }
            None => {
                let more = format!("Select the {count} {parts} in it");
                Press::new(label, more, Action::PickExportGroup(name.clone()))
            }
        }
    };
    let mut groups: Vec<_> = desk.export_groups.iter().map(press).collect();
    if let Some(now) = &desk.export_group {
        list.push(Setting::Text {
            label: "Group",
            more: "Hard parts with the same name here leave in a file of their own with \
                   *Export bones and flesh apart*. All files have the same skeleton."
                .to_owned(),
            value: now.as_deref().map(label_of).unwrap_or_default(),
            act: Box::new(Action::ExportGroup),
        });
        if now.is_some() {
            let more = "Hard parts without a group go with the bones";
            let none = Press::new("None", more, Action::ExportGroup(String::new()));
            groups.push(none);
        }
    }
    if !groups.is_empty() {
        let label = match desk.export_group {
            Some(_) => "Put it in",
            None => "Select all in",
        };
        list.push(Setting::Choice {
            label,
            options: groups,
        });
    }
    if !desk.export_groups.is_empty() {
        let eye = |(name, _): &(String, usize)| {
            let is_hidden = desk.hidden_groups.contains(name);
            let more = if is_hidden {
                "Bring it back"
            } else {
                "Hide it"
            };
            let act = Action::HideExportGroup(name.clone(), !is_hidden);
            Press::new(label_of(name), more, act).picked(!is_hidden)
        };
        list.push(Setting::Choice {
            label: "Show",
            options: desk.export_groups.iter().map(eye).collect(),
        });
    }
    list
}

/// The way back, with any tool in hand.
fn hidden(desk: &Desk<'_>) -> Vec<Setting> {
    let groups: Vec<_> = desk.hidden_groups.iter().map(|g| label_of(g)).collect();
    let what = match (desk.isolated, groups.is_empty()) {
        (None, true) => return Vec::new(),
        (None, false) => format!("Out of sight: {}.", groups.join(", ")),
        (Some(1), _) => "Only one part shows.".to_owned(),
        (Some(count), _) => format!("Only {count} parts show."),
    };
    let more = "Brings back the rest of the creature";
    vec![
        hint(what),
        Setting::Buttons(vec![Press::new("Show everything", more, Action::ShowAll)]),
    ]
}

/// How big the guts in hand are, and how full.
fn guts(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let Some(sac) = &desk.sac else {
        list.push(hint(
            "Click the creature to put guts in. Drag them to where they belong.",
        ));
        return;
    };
    let full = Slide::new("Full", sac.full, [0.0, Sac::FULLEST], Action::SacFull);
    list.push(Setting::Slide(full.between("empty", "bursting")));
    for (axis, label) in ["Wide", "Long", "Deep"].into_iter().enumerate() {
        let size = Slide::new(label, sac.size[axis], [0.2, 3.0], move |size| {
            Action::SacSize(axis, size)
        });
        list.push(Setting::Slide(size));
    }
    list.push(Setting::Buttons(vec![Press::new(
        "Take them out",
        "Removes these guts.",
        Action::DeleteSac,
    )]));
    if desk.tight < 0.2 {
        list.push(hint(
            "Pull the skin tight below, and it caves in where guts are missing.",
        ));
    }
}

/// To work on some parts with nothing in the way.
fn isolate(desk: &Desk<'_>) -> Option<Setting> {
    let more = "What is not selected is still there, but out of sight and out of the way";
    desk.can_isolate
        .then(|| Setting::Buttons(vec![Press::new("Hide the rest", more, Action::Isolate)]))
}

/// Takes out what only solid parts have, because it is too much for one list: what shapes them,
/// and what they look like.
fn solid(desk: &Desk<'_>, selected: &mut Vec<Setting>) -> [Vec<Setting>; 2] {
    const SHAPE: [&str; 8] = [
        "Skin over it",
        "Bulge around it",
        "Gap around it",
        "Sharp",
        "Full",
        "Hook",
        "Turn",
        "Hollow",
    ];
    const SURFACE: [&str; 5] = ["Ridges", "Rings", "Second color", "Mottling", "Shine"];
    let mut parts = [Vec::new(), Vec::new()];
    if desk.solid_colors.is_none() {
        return parts;
    }
    for setting in std::mem::take(selected) {
        let part = match &setting {
            Setting::Slide(slide) if SHAPE.contains(&&*slide.label) => 0,
            Setting::Slide(slide) if SURFACE.contains(&&*slide.label) => 1,
            Setting::Colors { .. } => 1,
            _ => {
                selected.push(setting);
                continue;
            }
        };
        parts[part].push(setting);
    }
    parts
}

/// How strongly the bones show.
pub const BONE_STRENGTH: &str = "Bone strength";

/// Only while they show.
fn bones(desk: &Desk<'_>) -> Vec<Setting> {
    let slide = Slide::new(
        BONE_STRENGTH,
        desk.bone_strength,
        [0.05, 1.0],
        Action::BoneStrength,
    );
    let slide = slide.between("faint", "solid");
    let slide = slide.more(
        desk.keymap
            .tell("How strongly the bones cover the flesh. `B` hides them."),
    );
    desk.show_bones
        .then_some(Setting::Slide(slide))
        .into_iter()
        .collect()
}

/// How deep down in the body the work is.
fn anatomy(desk: &Desk<'_>) -> Vec<Setting> {
    // The others look like the whole creature so far.
    let options = [
        (Anatomy::Clothes, "All"),
        (Anatomy::Skin, "Skin"),
        (Anatomy::Bones, "Bones"),
    ];
    let is_at = |to: Anatomy| match to {
        Anatomy::Clothes => desk.depth >= Anatomy::Hair,
        Anatomy::Skin => !desk.depth.is_bare() && desk.depth < Anatomy::Hair,
        _ => desk.depth.is_bare(),
    };
    let options = options
        .map(|(to, label)| Press::new(label, to.hint(), Action::Depth(to)).picked(is_at(to)));
    vec![Setting::Choice {
        label: "Show and work on",
        options: options.into(),
    }]
}

/// The hard bone at the selected joint.
fn bone(desk: &Desk<'_>) -> Vec<Setting> {
    let slides = desk.bone.iter().flatten().map(|dial| match *dial {
        BoneDial::Thickness(value) => {
            let act = |to| Action::Bone(BoneDial::Thickness(to));
            Slide::new("Bone thickness", value, [0.05, 1.5], act)
                .logarithmic()
                .more("Next to the flesh around it. Past 1 it is thicker than that.")
        }
        BoneDial::Width(value) => {
            let act = |to| Action::Bone(BoneDial::Width(to));
            Slide::new("Bone width", value, [0.2, 5.0], act)
                .logarithmic()
                .between("deep", "wide")
                .more("Wide and flat like a shoulder blade, or narrow and deep like a keel.")
        }
        BoneDial::Segments(count) => {
            let act = |to: f32| Action::Bone(BoneDial::Segments(to.round() as usize));
            let more = "Divides the bones of this limb evenly, like a spine. They stay one bone.";
            Slide {
                counts: true,
                ..Slide::new("Segments", count as f32, [1.0, 40.0], act).more(more)
            }
        }
    });
    slides.map(Setting::Slide).collect()
}

/// Only while it shows.
fn ground(desk: &Desk<'_>) -> Vec<Setting> {
    let Some(floor) = desk.floor.filter(|_| desk.shows_ground) else {
        return Vec::new();
    };
    let [low, high] = desk.floor_range;
    let range = [low.min(floor.height), high.max(floor.height)];
    let height = Slide::new("Height", floor.height, range, move |height| {
        Action::Floor(Floor { height, ..floor })
    });
    let more = "The ground stays where you put it while the creature moves. `G` hides it.";
    let more = desk.keymap.tell(more);
    let tilt = |label, which: usize, more| {
        let act = move |degrees: f32| {
            let mut floor = floor;
            floor.tilt[which] = degrees.to_radians();
            Action::Floor(floor)
        };
        let slide = Slide::new(label, floor.tilt[which].to_degrees(), [-45.0, 45.0], act);
        Setting::Slide(slide.more(more).between("downhill", "uphill"))
    };
    let under = "Makes the ground level and puts it right under the creature as it stands now";
    vec![
        Setting::Slide(height.more(more)),
        tilt("To the front", 0, "In degrees, the way the creature faces"),
        tilt(
            "To its left",
            1,
            "In degrees, toward the left side of the creature",
        ),
        Setting::Buttons(vec![Press::new(
            "Put under the creature",
            under,
            Action::FloorToFeet,
        )]),
    ]
}

fn selected_title(desk: &Desk<'_>) -> &'static str {
    if desk.has_stroke && desk.brushes.picked == Brush::Vein {
        return "This vein";
    }
    if desk.has_stroke {
        return "This stroke";
    }
    match desk.tunes {
        Tunes::Skin => "Pieces",
        Tunes::Row => "This row",
        Tunes::Split => "The split",
        Tunes::Strap => "This muscle",
        Tunes::Plate if desk.draws_ribs && desk.tool == Tool::Plate => "This rib",
        Tunes::Plate => "This plate",
        Tunes::String => "How it moves",
        Tunes::Fan => "This piece",
        Tunes::Eye => "This eye",
        Tunes::Mouth => "This mouth",
        Tunes::Lock if desk.hair_way == HairWay::Comb => "The comb",
        Tunes::Lock if desk.hair_way == HairWay::Paint => "The brush",
        Tunes::Lock if desk.hair_way == HairWay::Style => "The look",
        Tunes::Lock if desk.hair_way == HairWay::Feathers => match desk.has_lock {
            true => "This row",
            false => "The next row",
        },
        Tunes::Lock if desk.has_lock => "This lock",
        Tunes::Lock => "The next lock",
        Tunes::Web => "This skin",
        Tunes::Shape => "The pull",
        Tunes::Limb if desk.starts_limb => "This limb",
        Tunes::Nothing if desk.marks.len() > 1 => "These parts",
        Tunes::Limb | Tunes::Loose | Tunes::Nothing => "This joint",
    }
}

/// The brushes to sculpt with, also while old strokes are being changed.
pub fn brushes(desk: &Desk<'_>) -> Vec<Setting> {
    let mut list = Vec::new();
    brush(desk, &mut list);
    list
}

/// What belongs to a tool, in hand or not, whatever is selected.
pub fn tool(desk: &Desk<'_>, tool: Tool) -> Vec<Setting> {
    let mut list = Vec::new();
    match tool {
        Tool::Select => {
            if desk.pulls_row {
                list.push(hint("Now drag over the body. Go back to make it shorter."));
            } else if desk.tunes == Tunes::Nothing && desk.marks.is_empty() {
                list.push(hint("Click a part to see what you can set about it."));
                list.push(hint(format!(
                    "{}-click to pick several, or {}-drag a box around them.",
                    desk.keymap.cap(Role::Smooth).label(),
                    desk.keymap.make()
                )));
            }
        }
        // It has settings of its own while an expression is being made.
        Tool::Pose if desk.shaped.is_some() => {}
        Tool::Pose => {
            let relax = Press::new("Relax", "Let everything go back to rest", Action::Relax);
            list.push(Setting::Buttons(vec![
                play(desk),
                relax.unless(!desk.is_posed, "It is at rest"),
            ]));
            for (index, dial) in desk.face_dials.iter().enumerate() {
                let act = move |to| Action::OpenFace(index, to);
                let mut slide =
                    Slide::new(&*dial.label, dial.value, dial.range, act).more(dial.more);
                if dial.is_jaw {
                    slide = slide.degrees();
                }
                slide.ends = Some(["Shut", "Open"]);
                list.push(Setting::Slide(slide));
            }
            if desk.has_gaze {
                let more = "Turns all eyes to where you are looking from";
                let look = Press::new("Look at me", more, Action::LookAtMe);
                list.push(Setting::Buttons(vec![look]));
            }
            if desk.can_animate {
                list.push(Setting::Buttons(vec![animate(desk)]));
            }
            list.push(Setting::Choice {
                label: "A drag",
                options: pulls(desk),
            });
            list.extend(expressions::eyes(desk));
            if !desk.pins.is_empty() {
                let unpin = Press::new("Unpin all", "Lets every pin go", Action::Unpin);
                list.push(Setting::Buttons(vec![unpin]));
            }
            if desk.tone.is_none() {
                list.push(hint(
                    "Click a joint to pin it, or to set how firm it is and how it turns.",
                ));
            }
        }
        Tool::Stretch => {
            list.push(Setting::Switch {
                label: "Bring the rest of the limb",
                more: "Whether the limb beyond a joint comes along, or stays where it is"
                    .to_owned(),
                is_on: desk.limb_follows,
                act: Action::LimbFollows,
            });
            if desk.thickness.is_none() {
                list.push(hint("Click a joint to set how thick it is."));
            }
            if desk.depth.is_bare() {
                list.push(hint(
                    "Drag a segment of a divided bone along it. The ones around it give way.",
                ));
            }
        }
        Tool::Grow => {
            let way = |growth, label: &str, more: &str| {
                Press::new(label, more, Action::Growth(growth)).picked(desk.growth == growth)
            };
            list.push(Setting::Choice {
                label: "A new limb",
                options: vec![
                    way(Growth::Pull, "Straight", "Pulls it out to the pointer."),
                    way(
                        Growth::Draw,
                        "Drawn",
                        "Grows it along the line you draw, for horns, tentacles and tails. \
                         Scroll while you draw to make it thicker or thinner.",
                    ),
                ],
            });
            if desk.growth == Growth::Draw {
                let now = desk.drawn_limb;
                let mut strands = Slide::new(
                    "Strands",
                    now.strands as f32,
                    Drawn::STRANDS,
                    move |strands| {
                        let strands = strands.round() as u32;
                        Action::Drawn(Drawn { strands, ..now })
                    },
                )
                .more("Several twist around each other like a rope.");
                strands.counts = true;
                list.push(Setting::Slide(strands));
                let mut coil = Slide::new("Coil", now.coil, Drawn::COIL, move |coil| {
                    Action::Drawn(Drawn { coil, ..now })
                })
                .more("How wide it winds around your line, like a spring.");
                coil.ends = Some(["None", "Wide"]);
                list.push(Setting::Slide(coil));
                let mut tip = Slide::new("Tip", now.tip, Drawn::TIP, move |tip| {
                    Action::Drawn(Drawn { tip, ..now })
                })
                .more("How thick it is where it ends.");
                tip.ends = Some(["Pointed", "Blunt"]);
                list.push(Setting::Slide(tip));
            }
            if desk.thickness.is_none() {
                list.push(hint("Click a joint to set how thick it is."));
            }
        }
        Tool::Shape => {
            let spot = |spot, label: &str, more: &str| {
                Press::new(label, more, Action::ShapeSpot(spot)).picked(desk.shapes_spot == spot)
            };
            list.push(Setting::Choice {
                label: "A pull changes",
                options: vec![
                    spot(false, "All around", "The body gets wider or deeper there."),
                    spot(
                        true,
                        "One side",
                        "Only the skin near it comes along. A limb that you selected before goes \
                         first where it runs into others.",
                    ),
                ],
            });
            list.push(hint(if desk.shapes_spot {
                "Pull the ball of a thumb, a calf, a belly or a brow out of any limb, or push it in."
            } else {
                "Try a broad chest and a narrow waist."
            }));
        }
        Tool::Fan => fan(desk, &mut list),
        Tool::Web => {
            if desk.has_line {
                list.push(hint(
                    "Now drag the line. The mouse wheel makes the web thicker.",
                ));
            } else {
                list.push(hint(format!(
                    "Hold {} and draw a line. From one finger down and up the next, it fills in \
                     between them.",
                    desk.keymap.make()
                )));
                list.push(hint("Click a web to tune it, or drag it to pull its edge."));
            }
        }
        Tool::Muscle => {
            let kinds = MuscleKind::ALL.map(|kind| {
                Press::new(kind.label(), kind.hint(), Action::Muscles(kind))
                    .picked(desk.muscles == kind)
            });
            list.push(Setting::Choice {
                label: "New ones",
                options: kinds.into(),
            });
            if desk.dials.is_empty() && desk.tone.is_none() {
                list.push(hint(format!(
                    "Hold {} and drag {}",
                    desk.keymap.make(),
                    desk.muscles.hint()
                )));
            }
        }
        Tool::Fat => {
            let spot = |spot, label: &str, more: &str| {
                Press::new(label, more, Action::FattenSpot(spot))
                    .picked(!desk.stuffs && desk.fattens_spot == spot)
            };
            list.push(Setting::Choice {
                label: "A drag changes",
                options: vec![
                    spot(false, "Whole creature", "All of it at once."),
                    spot(true, "Just here", "Only the place you take hold of."),
                    Press::new(
                        "Guts",
                        "Soft insides that hold the skin out: a belly, a throat, a hump.",
                        Action::Stuff(true),
                    )
                    .picked(desk.stuffs),
                ],
            });
            if desk.stuffs {
                guts(desk, &mut list);
            } else if desk.fattens_spot {
                list.push(hint("Try a big belly, or skinny legs."));
            } else {
                let fat = Slide::new("Build", desk.fat, [-1.0, 1.0], Action::Fat)
                    .more("How much fat is on the whole creature.");
                list.push(Setting::Slide(fat.between("bony", "plump")));
            }
            let tight = Slide::new("Skin", desk.tight, [0.0, 1.0], Action::Tight)
                .more("Pulls the skin in until bones and muscles stop it.");
            list.push(Setting::Slide(tight.between("as shaped", "tight")));
            let jiggle = Slide::new("Jiggle", desk.jiggle, [0.0, 1.0], Action::Jiggle)
                .more("How far fat swings on after a movement.");
            list.push(Setting::Slide(jiggle.between("firm", "waterbed")));
            let squish = Slide::new("Squish", desk.squish, [0.0, 1.0], Action::Squish)
                .more("How much it gives way where it meets the ground. Bone stops it.");
            list.push(Setting::Slide(squish.between("hard", "soft")));
            let kinds = READY_FAT.map(|(label, more, kind)| {
                Press::new(label, more, Action::AddFat(label.to_owned(), kind))
            });
            list.push(hint("Or paint some on, wherever you want it:"));
            list.push(Setting::Buttons(kinds.into()));
        }
        Tool::Plate => {
            let kind = |ribs, label: &str, more: &str| {
                Press::new(label, more, Action::DrawRibs(ribs)).picked(desk.draws_ribs == ribs)
            };
            let around = "Draw around it. The end joins the start by itself.";
            list.push(Setting::Choice {
                label: "Draw a",
                options: vec![
                    kind(false, "Plate", around),
                    kind(true, "Rib", "Draw along it."),
                ],
            });
            if desk.dials.is_empty() {
                list.push(hint("Click one on the creature to tune it."));
            }
        }
        Tool::String => {
            list.push(Setting::Buttons(vec![play(desk)]));
            if desk.dials.is_empty() {
                list.push(hint("Click a plate or a heart to tune how it moves."));
            }
        }
        Tool::Scar => {
            let width = Slide::new("Width", desk.brush, Studio::BRUSHES, Action::Brush);
            list.push(Setting::Slide(width.more("[ and ]")));
        }
        Tool::Sculpt => sculpt(desk, &mut list),
        Tool::Skin => dress(desk, &mut list),
        Tool::Mask => mask(desk, &mut list),
        Tool::Vein => veins(desk, &mut list),
        Tool::Hair => hair(desk, &mut list),
        Tool::Cut => list.push(hint("Undo brings it back.")),
        Tool::Duplicate => match desk.to_match {
            None => list.push(hint("Click the limb that is done first.")),
            Some(0) => list.push(hint(desk.keymap.tell("Now Shift-click another one."))),
            Some(count) => {
                let more = "Every limb like this one gets what you made on it, at its own size.";
                let label = match count {
                    1 => "Do the other one like it".to_owned(),
                    count => format!("Do all {count} others like it"),
                };
                let all = Press::new(label, more, Action::DuplicateToAll);
                list.push(Setting::Buttons(vec![all]));
                if let Some(is_on) = desk.starts_over {
                    let more = "The others lose the sculpting and settings of their own and end up \
                                like the first one. Otherwise those stay on top of what is copied";
                    list.push(Setting::Switch {
                        label: "Start over from the first",
                        more: more.to_owned(),
                        is_on,
                        act: Action::StartOver,
                    });
                }
            }
        },
        Tool::Plug(tool) => {
            let one = desk.plugged.iter().find(|one| one.tool == Some(tool));
            list.extend(one.into_iter().flat_map(plug_dials));
        }
        Tool::Fuse => {
            if desk.dots.is_empty() && !desk.is_playing {
                let text = "Nothing touches yet. Pose two parts against each other first.";
                list.push(hint(text));
            }
        }
    }
    list
}

/// What links limbs, so that all of them are sculpted at once, for the one in hand.
fn link(desk: &Desk<'_>) -> Vec<Press> {
    let mut buttons = Vec::new();
    if !desk.is_linked {
        if desk.like > 1 {
            let more = "Sculpt one of them and all get it, each at its own size, until you \
                        release them.";
            let all = Action::Link { all: true };
            buttons.push(Press::new(format!("Link all {}", desk.like), more, all));
        }
        let more = "Links this one with the others that you link. Sculpt one and all get it.";
        let label = if desk.linked > 0 {
            "Link it too"
        } else {
            "Link"
        };
        buttons.push(Press::new(label, more, Action::Link { all: false }));
    }
    buttons.extend(release(desk));
    buttons
}

/// The same for limbs that are selected together.
fn link_group(desk: &Desk<'_>) -> Option<Setting> {
    let count = desk.can_link;
    let more = "Sculpt one of them and all get it, each at its own size, until you release them.";
    let link = Press::new(
        format!("Link these {count}"),
        more,
        Action::Link { all: false },
    );
    let presses = (count > 1).then_some(link).into_iter().chain(release(desk));
    let presses: Vec<_> = presses.collect();
    (!presses.is_empty()).then_some(Setting::Buttons(presses))
}

fn release(desk: &Desk<'_>) -> Option<Press> {
    let more = "Each limb keeps what was sculpted on it, and is on its own from now on.";
    (desk.linked > 0).then(|| {
        let label = format!("Release {} linked", desk.linked);
        Press::new(label, more, Action::ReleaseLink)
    })
}

fn hair(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let does = |way, label: &str, more: &str| {
        Press::new(label, more, Action::Hair(way)).picked(desk.hair_way == way)
    };
    let more = "Every drag lays the hair along the way of your hand. Shift does it too.";
    let more = &desk.keymap.tell(more);
    list.push(Setting::Choice {
        label: "Drag to",
        options: vec![
            does(HairWay::Pull, "Pull", "One lock out of the skin."),
            does(HairWay::Paint, "Paint", "Hair grows wherever you go."),
            does(HairWay::Comb, "Comb", more),
            does(
                HairWay::Style,
                "Style",
                "Waves, clumps and color for what is there.",
            ),
            does(HairWay::Feathers, "Feathers", "A whole row out of a limb."),
        ],
    });
    list.push(hint(desk.keymap.tell(if desk.hair_way == HairWay::Comb {
        "Hair keeps its length and stays out of the body."
    } else if desk.hair_way == HairWay::Paint {
        "It lies the way you drag, and leaves claws, plates, scales and scars bare unless you \
         start on one. Alt takes hair off, and Shift combs it."
    } else if desk.hair_way == HairWay::Style {
        "Set the look below and drag over hair to give it that. New hair gets it too."
    } else if desk.hair_way == HairWay::Feathers && desk.has_lock {
        "Drag the dots on the first and the last feather. The others fan out between them, and \
         open and shut with the limb."
    } else if desk.hair_way == HairWay::Feathers {
        "Pull a row out of a limb, as far as the feathers should be long."
    } else if desk.has_lock {
        "The next lock you pull comes out just like it."
    } else {
        "No fill at all makes a single hair, for a whisker or a lash."
    })));
    if desk.hair_way == HairWay::Style
        || matches!(desk.hair_way, HairWay::Pull | HairWay::Feathers) && desk.has_lock
    {
        let [root, tip] = desk.hair_colors.map(|color| color.to_array());
        list.push(Setting::Colors {
            colors: vec![("Roots", root), ("Tips", tip)],
            act: |colors| Action::HairColors([colors[0].into(), colors[1].into()]),
        });
    }
    if desk.hair_way == HairWay::Style && desk.has_hair {
        let more = "Every hair on this creature gets this look. Undo brings the old ones back.";
        let all = Press::new("Style all hair", more, Action::StyleAllHair);
        list.push(Setting::Buttons(vec![all]));
    }
}

fn sculpt(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let picks = |picks, label: &str, more: &str| {
        Press::new(label, more, Action::PickStrokes(picks)).picked(desk.picks_strokes == picks)
    };
    let more = "Change, move or delete what you sculpted before.";
    list.push(Setting::Choice {
        label: "Work on",
        options: vec![
            picks(false, "New strokes", "Every drag sculpts."),
            picks(true, "Old strokes", more),
        ],
    });
    if !desk.picks_strokes {
        if let Some(is_on) = desk.all_segments {
            list.push(Setting::Switch {
                label: "All segments at once",
                more: "What you sculpt on one segment of a bone goes on all of them, each at its \
                       own size. Switch it off to rough up single ones."
                    .to_owned(),
                is_on,
                act: Action::AllSegments,
            });
        }
        if desk.linked > 1 {
            let text = "What you sculpt on one linked limb goes on all of them.";
            list.push(hint(text));
        }
        if let Some(release) = release(desk) {
            list.push(Setting::Buttons(vec![release]));
        }
        brush(desk, list);
    } else if desk.has_stroke {
        list.push(hint(
            "Drag it to move it. Click it again for the one below.",
        ));
    } else {
        list.push(hint("Click a stroke to move it, change it or delete it."));
    }
}

/// The brush in hand, or the one that the stroke in hand was made with.
fn brush(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let brushes = desk.brushes;
    let in_hand = Deed::in_hand(brushes);
    let press = |deed: Deed| {
        let mut next = brushes;
        next.picked = deed.brush;
        // Another brush for the same stroke, as wide and as strong as it is.
        if desk.has_stroke {
            next.set_width(brushes.width());
            next.set_strength(brushes.strength());
        }
        next.set_strength(deed.signed(next.strength()));
        let look = deed.look();
        let press = Press::new(look.label, look.more, Action::Sculpt(next));
        Press {
            color: Some(look.color),
            ..press.picked(deed == in_hand)
        }
    };
    let rows = Deed::ROWS.iter().map(|row| &row[..]);
    let rows = rows.chain([&Deed::LAST[..]]).map(|row| {
        // What was pulled or cut has no other brush to be done with.
        let fits =
            |deed: &&Deed| !desk.has_stroke || Deed::kind(deed.brush) == Deed::kind(in_hand.brush);
        row.iter().filter(fits).map(|deed| press(*deed)).collect()
    });
    list.push(Setting::Pairs {
        label: "Brush",
        rows: rows.filter(|row: &Vec<_>| !row.is_empty()).collect(),
    });
    if in_hand.brush == Brush::Trim {
        if !desk.has_stroke {
            list.push(hint(desk.keymap.tell(
                "Drag a line across a part, starting beside it. The shaded side comes off. Hold Alt \
                 to take the other side.",
            )));
        }
        return;
    }
    if !desk.has_stroke {
        list.push(hint(desk.keymap.tell(
            "Hold Shift to smooth with any brush. Hold Alt for the opposite of the one in hand.",
        )));
    }
    if !desk.has_stroke {
        list.push(Setting::Switch {
            label: "Cut open",
            more: "Digs through the skin and shows the layers inside. They are in the Mask tool"
                .to_owned(),
            is_on: brushes.cuts,
            act: Action::Cuts,
        });
        if brushes.cuts {
            list.push(Setting::Switch {
                label: "Break bones",
                more: "Digs through bones too. Off, a cut ends at the bone and lays it bare"
                    .to_owned(),
                is_on: brushes.breaks_bones,
                act: Action::BreaksBones,
            });
            list.push(hint(if Brushes::can_cut(brushes.picked) {
                "It cuts as deep as you dig. The view does not show the layers yet, but exported \
                 textures do."
            } else {
                "Only Clay, Inflate, Crease and their opposites cut."
            }));
            for (label, more, field) in GASH {
                let mut gash = brushes.gash;
                let value = f32::from(*field(&mut gash)) / 100.0;
                let slide = Slide::new(label, value, [0.0, 1.0], move |v| {
                    let mut brushes = brushes;
                    *field(&mut brushes.gash) = (100.0 * v).round() as u8;
                    Action::Sculpt(brushes)
                });
                list.push(Setting::Slide(slide.more(more)));
            }
        }
    }
    let size = Slide::new("Size", brushes.width(), Brushes::WIDTHS, move |width| {
        let mut brushes = brushes;
        brushes.set_width(width);
        Action::Sculpt(brushes)
    });
    let keys = commands::size_keys(desk.keymap);
    list.push(Setting::Slide(size.logarithmic().more(keys)));
    // What moves goes where the hand goes.
    if !brushes.picked.grabs() {
        let strength = brushes.strength().abs();
        let slide = Slide::new("Strength", strength, [0.0, 1.0], move |to| {
            let mut brushes = brushes;
            brushes.set_strength(in_hand.signed(to));
            Action::Sculpt(brushes)
        });
        let keys = desk.keymap.tell("Ctrl+Shift+wheel");
        list.push(Setting::Slide(slide.more(keys)));
        if desk.has_pen && !desk.has_stroke {
            list.push(Setting::Switch {
                label: "Pen changes size",
                more: "A light touch is narrower too, and not only shallower".to_owned(),
                is_on: brushes.tapers,
                act: Action::Taper,
            });
        }
    }
}

/// What the creature or one limb of it wears.
fn dress(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    list.push(hint(match desk.dressed {
        Some(limb) => format!("Only {}", limb.replace('_', " ")),
        None => "The whole creature. Click a limb to dress only that one.".to_owned(),
    }));
    let looks = HideLook::ALL.map(|look| {
        let more = "Start from this one, then set it with the sliders";
        Press::new(look.label(), more, Action::HideLook(look))
    });
    list.push(Setting::Choice {
        label: "Look",
        options: looks.into(),
    });
    let Some([color, spots]) = desk.hide_colors else {
        return;
    };
    let places = [
        (false, "Everywhere", "All of the skin wears it"),
        (
            true,
            "Where I paint",
            "Drag over the skin to put it on in patches",
        ),
    ];
    let places = places.map(|(paints, label, more)| {
        Press::new(label, more, Action::PaintHide(paints)).picked(desk.is_hide_painted == paints)
    });
    list.push(Setting::Choice {
        label: "Worn",
        options: places.into(),
    });
    if desk.is_hide_painted {
        list.push(hint(
            desk.keymap
                .tell("Drag to paint them on. Alt takes them off."),
        ));
        list.push(paint_size(desk, desk.mask_brush));
        let more = "Below full strength they are smaller, flatter and further apart";
        list.push(paint_strength(desk.mask_brush, more.to_owned()));
    }
    let zones = HideZone::ALL.map(|zone| {
        let more = "What the sliders and colors change";
        Press::new(zone.label(), more, Action::HideZone(zone)).picked(desk.hide_zone == zone)
    });
    list.push(Setting::Choice {
        label: "Where",
        options: zones.into(),
    });
    list.push(Setting::Colors {
        colors: vec![("Color", color.to_array()), ("Spots", spots.to_array())],
        act: |colors| Action::HideColors([colors[0].into(), colors[1].into()]),
    });
    let more = "Back to bare skin";
    list.push(Setting::Buttons(vec![Press::new(
        "Take off",
        more,
        Action::Undress,
    )]));
}

/// The button that grows them comes first.
fn veins(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let look = desk.veins;
    let grow = match desk.has_veins {
        false => Press::new("Grow veins", "A whole network at once", Action::GrowVeins),
        true => Press::new(
            "Grow others",
            "Another pattern in the place of these. Undo brings them back.",
            Action::OtherVeins,
        ),
    };
    list.push(Setting::Buttons(vec![grow]));
    list.push(hint(match desk.veined {
        Some(limb) => format!(
            "Only on {} and what comes out of it",
            limb.replace('_', " ")
        ),
        None => "On the whole creature. Click bare skin to grow them on one limb.".to_owned(),
    }));
    let slide = |label, value, range, more: &str, act: fn(Veins, f32) -> Veins| {
        let slide = Slide::new(label, value, range, move |to| Action::Veins(act(look, to)));
        slide.more(more)
    };
    let count = slide(
        "How many",
        look.count as f32,
        Studio::VEIN_COUNTS,
        "Grows them anew when you let go. What you moved by hand is gone then, and undo brings it back.",
        |look, to| Veins {
            count: to.round() as usize,
            ..look
        },
    );
    let width = slide(
        "Thickness",
        look.width,
        Studio::VEIN_WIDTHS,
        "How thick all of them are. They stay where they are.",
        |look, width| Veins { width, ..look },
    );
    let height = slide(
        "Height",
        look.height,
        [-1.0, 1.0],
        "How far they stand out",
        |look, height| Veins { height, ..look },
    );
    let seed = slide(
        "Pattern",
        look.seed as f32,
        Studio::VEIN_SEEDS,
        "The same number grows the same veins on the same body.",
        |look, to| Veins {
            seed: to.round() as u32,
            ..look
        },
    );
    list.push(Setting::Slide(Slide {
        counts: true,
        ..count.logarithmic()
    }));
    list.push(Setting::Slide(width.logarithmic()));
    list.push(Setting::Slide(height.between("cracks", "ropes")));
    list.push(Setting::Slide(Slide {
        counts: true,
        ..seed
    }));
    let mut buttons = Vec::new();
    if desk.veined.is_some() {
        let more = "Grow them on all of it again";
        buttons.push(Press::new("Whole creature", more, Action::VeinsAllOver));
    }
    if desk.has_veins {
        let more = "Take them all off. Undo brings them back.";
        buttons.push(Press::new("Remove veins", more, Action::ClearVeins));
    }
    if !buttons.is_empty() {
        list.push(Setting::Buttons(buttons));
    }
}

/// How thick the vein in hand is, and how far it stands out.
fn vein(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let brushes = desk.brushes;
    let width = Slide::new(
        "Thickness",
        brushes.width(),
        Brushes::WIDTHS,
        move |width| {
            let mut brushes = brushes;
            brushes.set_width(width);
            Action::Sculpt(brushes)
        },
    );
    let height = Slide::new("Height", brushes.strength(), [-1.0, 1.0], move |height| {
        let mut brushes = brushes;
        brushes.set_strength(height);
        Action::Sculpt(brushes)
    });
    list.push(Setting::Slide(width.logarithmic()));
    list.push(Setting::Slide(height.between("cracks", "ropes")));
    list.push(hint(desk.keymap.tell(
        "Drag it to bend it. `Delete` takes it off, with all that come out of it.",
    )));
}

/// How broad the brush for masks is.
fn paint_size(desk: &Desk<'_>, brush: MaskBrush) -> Setting {
    let size = Slide::new("Size", brush.width, Brushes::WIDTHS, move |width| {
        Action::MaskBrush(MaskBrush { width, ..brush })
    });
    let keys = commands::size_keys(desk.keymap);
    Setting::Slide(size.logarithmic().more(keys))
}

/// How much paint a stroke leaves.
fn paint_strength(brush: MaskBrush, more: String) -> Setting {
    let strength = Slide::new("Strength", brush.strength, [0.05, 1.0], move |strength| {
        Action::MaskBrush(MaskBrush { strength, ..brush })
    });
    Setting::Slide(strength.more(more))
}

/// How the brush for paint touches down.
fn tip(brush: MaskBrush, list: &mut Vec<Setting>) {
    let act = move |tip| Action::MaskBrush(MaskBrush { tip, ..brush });
    let ready = Tip::presets().map(|(label, more, tip)| {
        Press::new(label, more, act(tip)).picked(brush.tip.is_like(&tip))
    });
    list.push(Setting::Choice {
        label: "Brush",
        options: ready.into(),
    });
    let stamps = Stamp::ALL.map(|(stamp, _, label)| {
        let tip = Tip { stamp, ..brush.tip };
        let more = "What it leaves where it touches down";
        Press::new(label, more, act(tip)).picked(brush.tip.stamp == stamp)
    });
    list.push(Setting::Choice {
        label: "Stamp",
        options: stamps.into(),
    });
    for (label, more, range, field) in TIP {
        let now = f32::from(*field(&mut brush.tip.clone())) / 100.0;
        let slide = Slide::new(label, now, range, move |value| {
            let mut tip = brush.tip;
            *field(&mut tip) = (100.0 * value).round() as u8;
            act(tip)
        });
        list.push(Setting::Slide(slide.more(more)));
    }
}

fn mask(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    list.push(Setting::Own(Own::Masks));
    let more = "What the inside of the creature is made of. It shows where you cut it open.";
    list.push(Setting::Buttons(vec![Press::new(
        "+ Layer inside",
        more,
        Action::AddInside,
    )]));
    let in_hand = desk.picked_mask.and_then(|i| Some((i, desk.masks.get(i)?)));
    if let Some((picked, mask, thick)) = in_hand.and_then(|(i, mask)| Some((i, mask, mask.inside?)))
    {
        inside(desk, picked, mask, thick, list);
        return;
    }
    let brush = desk.mask_brush;
    list.push(paint_size(desk, brush));
    let picked = desk.picked_mask.and_then(|picked| desk.masks.get(picked));
    let is_solid = picked.is_some_and(MaskLabel::is_solid);
    let more = "How much one stroke leaves. Go over it again for more. Ctrl+Shift+wheel";
    let more = desk.keymap.tell(more);
    if is_solid {
        list.push(hint(desk.keymap.tell(
            "Each patch you paint moves as one piece. The gaps between them bend. Alt makes it \
             soft again.",
        )));
    } else {
        list.push(paint_strength(brush, more));
        tip(brush, list);
    }
    let Some(picked) = desk.picked_mask else {
        return;
    };
    let Some(mask) = desk.masks.get(picked) else {
        return;
    };
    if let Some(kind) = mask.fat.filter(|_| !mask.is_locked) {
        fat_kind(kind, list);
    }
    list.push(Setting::Switch {
        label: "Export",
        more: "Whether this mask comes out as a texture".to_owned(),
        is_on: mask.exports,
        act: Action::ExportMask,
    });
    let mut below = desk.masks[..picked].iter();
    let has_below = below.any(|label| label.inside.is_none() && !label.is_solid());
    if !is_solid && !mask.is_locked {
        finish(desk, mask.finish, has_below, list);
    }
    if !is_solid && mask.finish.is_some() {
        layer(picked, mask, desk.masks.len(), has_below, list);
    }
    list.push(Setting::Switch {
        label: "Lock",
        more: "Keeps brushes and other changes off it".to_owned(),
        is_on: mask.is_locked,
        act: Action::LockMask,
    });
    if mask.is_locked {
        return;
    }
    let clear = "Take all paint off this mask";
    let delete = "Undo brings it back";
    list.push(Setting::Buttons(vec![
        Press::new("Clear", clear, Action::ClearMask(picked)),
        Press::new("Delete mask", delete, Action::RemoveMask(picked)),
    ]));
}

/// What painted fat is like.
fn fat_kind(kind: FatKind, list: &mut Vec<Setting>) {
    let mut slide =
        |label, more: &str, ends: [&'static str; 2], field: fn(&mut FatKind) -> &mut f32| {
            let mut now = kind;
            let slide = Slide::new(label, *field(&mut now), [0.0, 1.0], move |v| {
                let mut kind = kind;
                *field(&mut kind) = v;
                Action::FatKind(kind)
            });
            list.push(Setting::Slide(slide.more(more).between(ends[0], ends[1])));
        };
    let thick = "How far it holds the skin out";
    slide("Thick", thick, ["thin", "huge"], |kind| &mut kind.thick);
    let loose = "How much it swings when the creature moves";
    slide("Jiggle", loose, ["firm", "waterbed"], |kind| {
        &mut kind.loose
    });
    let hang = "How much of it has sunk to the bottom";
    slide("Hang", hang, ["even", "saggy"], |kind| &mut kind.hang);
    let lumps = "How uneven it is";
    slide("Lumps", lumps, ["smooth", "lumpy"], |kind| &mut kind.lumps);
}

/// One of the layers that the creature has inside.
fn inside(
    desk: &Desk<'_>,
    picked: usize,
    mask: &MaskLabel,
    within: Within,
    list: &mut Vec<Setting>,
) {
    list.push(hint(
        "It shows where you cut with Cut open on in the Sculpt tool. The top one is right under \
         the surface, and the lowest has no end.",
    ));
    if let Some(look) = mask.finish.filter(|_| !mask.is_locked) {
        let even = "As thick everywhere as you say";
        let bones = "Wherever a plate, a claw or another solid part is";
        let muscles = "Wherever a muscle is";
        let is_even = matches!(within, Within::Depth(_));
        let shapes = [
            ("Even", even, Within::Depth(0.005), is_even),
            ("Bones", bones, Within::Bones, within == Within::Bones),
            (
                "Muscles",
                muscles,
                Within::Muscles,
                within == Within::Muscles,
            ),
        ];
        let shapes = shapes.map(|(label, more, to, is_now)| {
            let to = match within {
                Within::Depth(thick) if is_now => Within::Depth(thick / desk.girth),
                _ => to,
            };
            Press::new(label, more, Action::Inside(to)).picked(is_now)
        });
        list.push(Setting::Choice {
            label: "Shape",
            options: shapes.into(),
        });
        if let Within::Depth(thick) = within {
            let to = |thick| Action::Inside(Within::Depth(thick));
            let slide = Slide::new("Thickness", thick / desk.girth, [0.0005, 0.2], to);
            let more = "How deep you dig before the next one shows";
            list.push(Setting::Slide(slide.logarithmic().more(more)));
        }
        surface(look, list);
    }
    layer(picked, mask, desk.masks.len(), false, list);
    list.push(Setting::Switch {
        label: "Lock",
        more: "Keeps changes off it".to_owned(),
        is_on: mask.is_locked,
        act: Action::LockMask,
    });
    if !mask.is_locked {
        list.push(Setting::Buttons(vec![Press::new(
            "Delete layer",
            "Undo brings it back",
            Action::RemoveMask(picked),
        )]));
    }
}

/// How the look of a mask goes with those of the others.
fn layer(picked: usize, mask: &MaskLabel, count: usize, has_below: bool, list: &mut Vec<Setting>) {
    list.push(Setting::Switch {
        label: "Hide",
        more: "Leaves its look out. The paint stays".to_owned(),
        is_on: mask.is_hidden,
        act: Action::HideMask,
    });
    if !mask.is_locked && mask.inside.is_none() {
        let strength = f32::from(mask.strength) / 100.0;
        let slide = Slide::new("How much shows", strength, [0.0, 1.0], Action::MaskStrength);
        list.push(Setting::Slide(
            slide.more("How well its look covers what is below"),
        ));
        let press = |(blend, _, name, more)| {
            Press::new(name, more, Action::MaskBlend(blend)).picked(mask.blend == blend)
        };
        list.push(Setting::Choice {
            label: "Mixes as",
            options: PaintBlend::ALL.into_iter().map(press).collect(),
        });
        if has_below || mask.clings {
            list.push(Setting::Switch {
                label: "Only on the one below",
                more: "Shows only where the layer below it is, even if that is hidden".into(),
                is_on: mask.clings,
                act: Action::MaskClings,
            });
        }
    }
    let mut moves = Vec::new();
    if picked + 1 < count {
        let more = "Covers the look of the next one up";
        moves.push(Press::new("Move up", more, Action::MoveMask(picked, true)));
    }
    if picked > 0 {
        let more = "Goes below the look of the next one down";
        moves.push(Press::new(
            "Move down",
            more,
            Action::MoveMask(picked, false),
        ));
    }
    if !moves.is_empty() {
        list.push(Setting::Buttons(moves));
    }
}

/// A look to start from: what to call it, what it is, and the look.
type Material = (&'static str, &'static str, Finish);

/// Materials to start from. Each finds its own places, and all of it can be changed.
fn materials() -> [Material; 8] {
    let look = |color, [shine, pores, metal]: [u8; 3], places| Finish {
        color,
        shine,
        pores,
        metal,
        places,
        ..Finish::SCAR
    };
    let nowhere = Places::default();
    let grime = Places {
        folds: 90,
        patchy: 25,
        ..nowhere
    };
    let slime = Places {
        folds: 80,
        top: 40,
        patchy: 40,
        ..nowhere
    };
    let taut = Places {
        bone: 90,
        ..nowhere
    };
    let blush = Places {
        thin: 80,
        ..nowhere
    };
    let gilt = Places {
        edges: 100,
        patchy: 35,
        ..nowhere
    };
    let moss = Finish {
        spread: Spread {
            contrast: 75,
            blotches: 25,
            ..Spread::default()
        },
        ..look(
            [0x3d, 0x4a, 0x1c],
            [5, 0, 0],
            Places {
                folds: 80,
                seams: 90,
                top: 45,
                patchy: 50,
                ..nowhere
            },
        )
    };
    let scuffs = Finish {
        wears: 35,
        spread: Spread {
            size: 20,
            contrast: 40,
            blotches: 10,
            ..Spread::default()
        },
        ..look(
            [0x95, 0x5f, 0x57],
            [40, 0, 0],
            Places {
                edges: 100,
                patchy: 50,
                ..nowhere
            },
        )
    };
    [
        (
            "Old scar",
            "Pale and smooth, where you paint it",
            Finish::SCAR,
        ),
        (
            "Grime",
            "Dull and dark, down in the folds",
            look([0x24, 0x1a, 0x14], [15, 60, 0], grime),
        ),
        (
            "Slime",
            "Wet, in the folds and on top",
            look([0x5c, 0x5a, 0x2c], [95, 0, 0], slime),
        ),
        (
            "Tight skin",
            "Pale, where bone is close below",
            look([0xa8, 0x74, 0x62], [55, 40, 0], taut),
        ),
        (
            "Blood below",
            "Red, where the skin is thin",
            look([0x9c, 0x22, 0x20], [50, 80, 0], blush),
        ),
        (
            "Gilded",
            "Worn gold on every edge",
            look([0xd4, 0xa0, 0x4a], [75, 0, 100], gilt),
        ),
        ("Moss", "Green, in seams and folds and on top", moss),
        (
            "Scuffed",
            "Edges worn off, down to the layers inside",
            scuffs,
        ),
    ]
}

/// How much of a mask's look goes to each place by itself: what to call it, what it is, and
/// which number.
type Place = (&'static str, &'static str, fn(&mut Places) -> &mut u8);
const PLACES: [Place; 11] = [
    (
        "Everywhere",
        "On the whole creature, claws and shells too",
        |to| &mut to.everywhere,
    ),
    ("Folds", "Down in creases and between scales", |to| {
        &mut to.folds
    }),
    ("Seams", "Where plates and claws meet the skin", |to| {
        &mut to.seams
    }),
    ("Edges", "On ridges, rims and points", |to| &mut to.edges),
    ("Over bone", "Where bone is close below the skin", |to| {
        &mut to.bone
    }),
    ("Thin skin", "Where light comes through, as in ears", |to| {
        &mut to.thin
    }),
    ("Over muscle", "Where a muscle is close below", |to| {
        &mut to.muscle
    }),
    ("On top", "On what faces up, as dust or snow does", |to| {
        &mut to.top
    }),
    ("On the one below", "Wherever the layer below it is", |to| {
        &mut to.below
    }),
    (
        "Around the one below",
        "Along the edge of the layer below it, like a rim",
        |to| &mut to.around,
    ),
    (
        "Patchy",
        "Breaks all of that up into blotches. By itself, blotches all over",
        |to| &mut to.patchy,
    ),
];

/// What the brush makes of a cut.
type Cutting = (&'static str, &'static str, fn(&mut Gash) -> &mut u8);
const GASH: [Cutting; 3] = [
    ("Ragged", "Sliced clean, or torn to shreds", |to| {
        &mut to.ragged
    }),
    ("Wet", "How much it glistens", |to| &mut to.wet),
    ("Burnt", "Charred, most of all around the rim", |to| {
        &mut to.burnt
    }),
];

/// How a brush for paint touches down.
type Tipping = (
    &'static str,
    &'static str,
    [f32; 2],
    fn(&mut Tip) -> &mut u8,
);
const TIP: [Tipping; 6] = [
    ("Hardness", "How sharp its edge is", [0.0, 1.0], |tip| {
        &mut tip.hardness
    }),
    (
        "Spacing",
        "How far apart the stamps are. At 1 they just touch",
        [0.08, 2.5],
        |tip| &mut tip.spacing,
    ),
    ("Turn", "Turns each stamp at random", [0.0, 1.0], |tip| {
        &mut tip.turn
    }),
    (
        "Vary size",
        "Makes some stamps smaller",
        [0.0, 1.0],
        |tip| &mut tip.sizes,
    ),
    (
        "Scatter",
        "Throws them off to the side",
        [0.0, 1.0],
        |tip| &mut tip.scatter,
    ),
    (
        "Vary strength",
        "Makes some stamps weaker",
        [0.0, 1.0],
        |tip| &mut tip.fading,
    ),
];

/// What a look does that only textures show.
type Depth = (&'static str, &'static str, fn(&mut Finish) -> &mut i8);
const DEPTHS: [Depth; 2] = [
    (
        "Height",
        "Stands out of the skin, or sinks in. Shows in exported textures",
        |look| &mut look.raised,
    ),
    (
        "Light through",
        "Lets more light into the flesh, or less. Shows in exported textures",
        |look| &mut look.light,
    ),
];

/// How a look spreads over its places.
type Spreading = (&'static str, &'static str, fn(&mut Finish) -> &mut u8);
const SPREAD: [Spreading; 5] = [
    (
        "Fold size",
        "Only fine folds and edges, or broad ones",
        |to| &mut to.spread.size,
    ),
    ("Contrast", "Fades out softly, or ends at once", |to| {
        &mut to.spread.contrast
    }),
    ("Patch size", "How large its blotches are", |to| {
        &mut to.spread.blotches
    }),
    ("Shuffle", "Puts the blotches elsewhere", |to| {
        &mut to.spread.seed
    }),
    (
        "Wears off",
        "How deep it eats into the surface, to show the layers inside",
        |to| &mut to.wears,
    ),
];

/// What the creature looks like where a mask is painted.
fn finish(desk: &Desk<'_>, finish: Option<Finish>, has_below: bool, list: &mut Vec<Setting>) {
    let none = "The mask is only for other programs";
    let own = "What you paint gets this look, here and in what you export";
    let look = finish.unwrap_or(Finish::SCAR);
    list.push(Setting::Choice {
        label: "Skin there",
        options: vec![
            Press::new("Unchanged", none, Action::MaskFinish(None)).picked(finish.is_none()),
            Press::new("Own look", own, Action::MaskFinish(Some(look))).picked(finish.is_some()),
        ],
    });
    if finish.is_none() {
        return;
    }
    let materials = materials().map(|(label, more, material)| {
        Press::new(label, more, Action::MaskFinish(Some(material))).picked(look == material)
    });
    list.push(Setting::Choice {
        label: "Material",
        options: materials.into(),
    });
    let turned = |to: Finish| Action::MaskFinish(Some(to));
    let color = Finish {
        keeps_color: !look.keeps_color,
        ..look
    };
    let shine = Finish {
        keeps_shine: !look.keeps_shine,
        ..look
    };
    list.push(Setting::Choice {
        label: "It changes",
        options: vec![
            Press::new("Color", "Off, the color below stays", turned(color))
                .picked(!look.keeps_color),
            Press::new("Shine", "Off, shine, pores and metal stay", turned(shine))
                .picked(!look.keeps_shine),
        ],
    });
    surface(look, list);
    for (label, more, field) in DEPTHS {
        let value = f32::from(*field(&mut look.clone())) / 100.0;
        let slide = Slide::new(label, value, [-1.0, 1.0], move |v| {
            let mut look = look;
            *field(&mut look) = (100.0 * v).round() as i8;
            Action::MaskFinish(Some(look))
        });
        list.push(Setting::Slide(slide.more(more)));
    }
    list.push(hint(desk.keymap.tell(
        "Where it goes by itself. Paint for more of it, and Alt wipes it off.",
    )));
    for (label, more, field) in PLACES {
        let mut now = look;
        let value = f32::from(*field(&mut now.places)) / 100.0;
        let mut only = Places::default();
        *field(&mut only) = 1;
        let follows = only.below + only.around > 0;
        if follows && !has_below && value == 0.0 {
            continue;
        }
        let slide = Slide::new(label, value, [0.0, 1.0], move |v| {
            let mut look = look;
            *field(&mut look.places) = (100.0 * v).round() as u8;
            Action::MaskFinish(Some(look))
        });
        list.push(Setting::Slide(slide.more(more)));
    }
    for (label, more, field) in SPREAD {
        let mut now = look;
        let value = f32::from(*field(&mut now)) / 100.0;
        let slide = Slide::new(label, value, [0.0, 1.0], move |v| {
            let mut look = look;
            *field(&mut look) = (100.0 * v).round() as u8;
            Action::MaskFinish(Some(look))
        });
        list.push(Setting::Slide(slide.more(more)));
    }
}

/// The color of a look, and how it shines.
fn surface(look: Finish, list: &mut Vec<Setting>) {
    if !look.keeps_color {
        list.push(Setting::Colors {
            colors: vec![("Color", look.light().to_array())],
            act: |colors| Action::MaskColor(colors[0]),
        });
    }
    if look.keeps_shine {
        return;
    }
    let mut slide = |label, more: &str, field: fn(&mut Finish) -> &mut u8| {
        let mut now = look;
        let value = f32::from(*field(&mut now)) / 100.0;
        let slide = Slide::new(label, value, [0.0, 1.0], move |v| {
            let mut look = look;
            *field(&mut look) = (100.0 * v).round() as u8;
            Action::MaskFinish(Some(look))
        });
        list.push(Setting::Slide(slide.more(more)));
    };
    slide("Shine", "Dull, or wet", |look| &mut look.shine);
    let pores = "How much is left of them. Scars have none";
    slide("Pores", pores, |look| &mut look.pores);
    slide("Metal", "From skin to bare metal", |look| &mut look.metal);
}

fn fan(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let key = desk.keymap.make();
    let eye = format!(
        "Hold {key} and click the skin to open an eye. Drag its middle to move it, or its edge to \
         shape it."
    );
    let mouth = format!(
        "Hold {key} and click the end of a limb to cut a mouth. Drag a jaw to open it, its lips to \
         bend them, or a tooth to make it longer."
    );
    let pieces = desk.pieces.iter().map(|piece| {
        let more =
            format!("What a drag with {key} held pulls out of the body. Scroll while you pull.");
        let is_next = desk.feature.is_none() && desk.piece.as_ref() == Some(piece);
        Press::new(piece_label(piece), more, Action::Piece(piece.clone())).picked(is_next)
    });
    let features = [
        (Feature::Eye, "Eye", eye.clone()),
        (Feature::Mouth, "Mouth", mouth.clone()),
    ];
    let features = features.map(|(feature, label, more)| {
        Press::new(label, more, Action::Feature(feature)).picked(desk.feature == Some(feature))
    });
    list.push(Setting::Choice {
        label: "Add",
        options: pieces.chain(features).collect(),
    });
    if desk.pieces.is_empty() {
        let text = "There are no pieces. Select a limb and click Keep as piece.";
        list.push(hint(text));
    }
    match desk.feature {
        Some(Feature::Mouth) if desk.dials.is_empty() => list.push(hint(mouth)),
        Some(Feature::Eye) if desk.pupil.is_none() => list.push(hint(eye)),
        _ => {}
    }
}

/// For muscles that run the wrong way.
fn rerun() -> Setting {
    Setting::Buttons(vec![
        Press::new(
            "Quarter turn",
            "They run across the way they do now",
            Action::TurnMuscles,
        ),
        Press::new(
            "Swap ends",
            "What holds on at one end goes to the other, such as the wide side of a fan",
            Action::FlipMuscles,
        ),
    ])
}

/// What belongs to the part that is selected, besides its dials.
fn selected(desk: &Desk<'_>) -> Vec<Setting> {
    let mut list = Vec::new();
    if desk.has_stroke && desk.brushes.picked == Brush::Vein {
        vein(desk, &mut list);
        return list;
    }
    if desk.has_stroke {
        brush(desk, &mut list);
        return list;
    }
    match (desk.tool, desk.tunes) {
        (Tool::Select, _) if desk.pulls_row => list.push(row(desk)),
        (Tool::Select, Tunes::Row) => {
            let count = desk.marks.len();
            list.push(hint(format!("{count} in a row. Drag one and they all go.")));
        }
        (Tool::Select, Tunes::Strap) if !desk.dials.is_empty() => {
            list.push(rerun());
            list.push(hint(
                "Drag a dot to move where they hold on. The ring turns them. Click one again to \
                 have it alone, and drag its diamond to bend it.",
            ));
        }
        (Tool::Select | Tool::Fan, Tunes::Eye) => eye(desk, &mut list),
        (Tool::Select | Tool::Fan, Tunes::Mouth) if !desk.dials.is_empty() => {
            if let Some([inside, teeth]) = desk.mouth_colors {
                list.push(Setting::Colors {
                    colors: vec![("Inside", inside.into()), ("Teeth", teeth.into())],
                    act: |colors| Action::MouthColors([colors[0], colors[1]]),
                });
            }
            list.push(hint("Click a joint of the head to move that instead."));
        }
        (Tool::Select, Tunes::Fan) => {
            list.push(hint(
                "Click a finger to change that one alone, or the skin again for just that skin.",
            ));
        }
        (Tool::Select | Tool::Web, Tunes::Web) if !desk.dials.is_empty() => {
            list.push(hint(
                "Drag the skin to pull its edge further out, or back in.",
            ));
        }
        (Tool::Select | Tool::Plate, Tunes::Plate) if !desk.dials.is_empty() => {
            skin(desk, &mut list);
            if desk.tool == Tool::Select {
                let mut buttons = Vec::new();
                if desk.can_row {
                    buttons.push(row_press(desk));
                }
                buttons.extend(copy(desk));
                if !buttons.is_empty() {
                    list.push(Setting::Buttons(buttons));
                }
                let text = "Double-click a plate for a hole, or a dot for a sharp corner.";
                list.push(hint(text));
            }
        }
        (Tool::Select, _) if desk.thickness.is_none() && !desk.starts_limb => {
            if desk.marks.len() > 1 {
                let count = desk.marks.len();
                list.push(hint(format!(
                    "{count} parts. Drag one and they all go. Delete takes them out."
                )));
            }
            // With nothing selected it is with what belongs to the whole creature.
            if !desk.marks.is_empty() {
                list.extend(link_group(desk));
            }
            list.extend(isolate(desk));
            if desk.is_group_locked.is_some() {
                list.push(Setting::Own(Own::GroupLock));
            }
            if let Some(is_tied) = desk.is_tied {
                let (label, more) = if is_tied {
                    ("Untie ends", "The two limbs move on their own again")
                } else {
                    let more = "The ends of these two limbs move as one from now on, like hands \
                                that have grown together. Pull either and the other comes along.";
                    ("Tie ends together", more)
                };
                let tie = Press::new(label, more, Action::TieEnds(!is_tied));
                list.push(Setting::Buttons(vec![tie]));
            }
            if desk.can_join {
                let join = Press::new("Join", "Make one plate of these two", Action::Join);
                list.push(Setting::Buttons(vec![join]));
            }
        }
        (Tool::Select | Tool::Stretch | Tool::Grow, _) => {
            joint(desk, &mut list);
            if desk.tool == Tool::Select {
                list.extend(isolate(desk));
            }
        }
        (Tool::Pose, _) => {
            list.extend(tone(desk));
            if let Some(is_on) = desk.is_pinned {
                list.push(Setting::Switch {
                    label: "Pinned",
                    more: "It stays exactly here while you pull anything else, like a planted \
                           foot."
                        .to_owned(),
                    is_on,
                    act: Action::Pin,
                });
            }
            if desk.is_broken {
                let more = "Snaps the joint back to where its limits allow";
                list.push(Setting::Buttons(vec![Press::new(
                    "Heal",
                    more,
                    Action::Heal,
                )]));
            }
            list.extend(set_limits(desk));
        }
        (Tool::Muscle, _) => {
            // A strung muscle has a tone of its own.
            if desk.dials.is_empty() {
                list.extend(tone(desk));
            } else {
                list.push(rerun());
                list.push(hint(
                    "Drag a dot at an end to move where it holds on, or one in the middle to slide \
                     its bulge along. The diamond bends it around things. Drag its flesh or an arrow to move all of it, and the \
                     square beside a bulge to make that thicker.",
                ));
            }
        }
        _ => {}
    }
    list
}

/// Sets a limit without any numbers: pose the joint as far as it should go, and press this.
/// At a limit it lets the joint go on instead.
fn stop_here(stop: Stop) -> Press {
    let [does, doing] = match stop.way {
        TurnGrip::Sway => ["lean", "leaning"],
        TurnGrip::Twist => ["twist", "twisting"],
        _ => ["bend", "bending"],
    };
    let degrees = stop.angle.to_degrees().round();
    if stop.is_limit {
        let more = format!(
            "It stops at {degrees}° now. This takes that limit away, so that you can set another."
        );
        return Press::new(format!("Let it {does} further"), more, Action::GoFurther);
    }
    let more = format!(
        "Makes this the farthest it goes this way: {degrees}°. Then turn it the other way and do \
         the same."
    );
    Press::new(format!("Stop {doing} here"), more, Action::StopHere)
}

/// The way to the limits, which only show once they are asked for.
fn set_limits(desk: &Desk<'_>) -> Option<Setting> {
    desk.turning?;
    let more = "How far this joint bends and twists, so that you cannot overextend it.";
    let mut presses = vec![Press::new("Set limits", more, Action::SetLimits(true))];
    if let Some(stop) = desk.stop {
        presses.insert(0, stop_here(stop));
    }
    Some(Setting::Buttons(presses))
}

fn joint(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    // A whole limb has a dial for that.
    if let Some(thickness) = desk.thickness {
        let most = thickness.max(0.2);
        let slide = Slide::new("Thickness", thickness, [0.002, most], Action::Thickness);
        let slide = slide.logarithmic().more("[ and ]");
        list.push(Setting::Slide(slide.sized(2.0 * thickness, desk)));
    }
    list.extend(bone(desk));
    if !desk.depth.is_bare() {
        list.extend(creases(desk));
    }
    if let Some(colors) = desk.solid_colors {
        list.push(Setting::Colors {
            colors: ["Color", "Second"].into_iter().zip(colors).collect(),
            act: |colors| Action::SolidColors([colors[0], colors[1]]),
        });
    }
    if let Some(color) = desk.gap_color {
        list.push(Setting::Colors {
            colors: vec![("Skin in the gap", color)],
            act: |colors| Action::GapColor(colors[0]),
        });
    }
    if desk.turning.is_some() {
        list.push(Setting::Own(Own::Lock));
        list.extend(set_limits(desk));
    }
    if let Some(is_on) = desk.is_curved {
        list.push(Setting::Switch {
            label: "Smooth curve",
            more: "Runs the bones of this limb through its joints as one smooth curve, like a \
                   spine or a rib, instead of straight from joint to joint. Drag the dot in \
                   the middle of a bone to bend that one more."
                .to_owned(),
            is_on,
            act: Action::Curved,
        });
    }
    if let Some(is_on) = desk.is_secondary {
        list.push(Setting::Switch {
            label: "Secondary bone",
            more: "This limb still holds muscles, shapes the flesh and moves, but it is not in \
                   the exported skeleton. Its bones show as blue dashes. What grows from it can \
                   still be primary."
                .to_owned(),
            is_on,
            act: Action::Secondary,
        });
    }
    let mut buttons = Vec::new();
    if desk.has_bow {
        let more = "Makes the bones of this limb straight again. Double-click the dot in the \
                    middle of a bone for that one alone.";
        buttons.push(Press::new("Straighten", more, Action::Straighten));
    }
    if desk.has_whole_limb && !desk.starts_limb {
        let more = "Move, turn and size all of it. A click on its flesh does the same.";
        buttons.push(Press::new("Whole limb", more, Action::WholeLimb));
    }
    if desk.is_one_piece {
        let more = "Show the points inside of it, to bend it by hand or to add more of them.";
        buttons.push(Press::new("Its points", more, Action::ItsPoints));
    }
    if desk.can_row {
        buttons.push(row_press(desk));
    }
    if desk.can_split {
        let more = "Splits the limb in two along its length, from this joint on. A hand shares \
                    out its fingers.";
        buttons.push(Press::new("Split in two", more, Action::Split));
    }
    buttons.extend(copy(desk));
    if desk.can_keep {
        let more = "Save this limb and all that is on it, to drag it out of any creature. \
                    Sculpting and scars come along.";
        buttons.push(Press::new("Keep as piece", more, Action::KeepPiece));
    }
    if desk.starts_limb {
        buttons.extend(link(desk));
    }
    if desk.alike > 0 {
        let more = "Every finger, toe or spine like the one that this grows from gets the \
                    same. Click it again after a change, and they all follow.";
        buttons.push(Press::new("Copy to the rest", more, Action::GiveToAlike));
    }
    if !buttons.is_empty() {
        list.push(Setting::Buttons(buttons));
    }
    if desk.is_one_piece {
        list.push(hint(
            "All of it as one piece: drag it to move it over the skin, the arrow to push it in or \
             pull it out, and the ring to turn it. The dot at its tip points it and makes it \
             longer, the one on its side makes it thicker, and the one on its curve hooks it.",
        ));
    } else if desk.starts_limb {
        list.push(hint(
            "The whole limb: drag its middle to slide it, the dot to swing it, and the ring to \
             turn which way it faces.",
        ));
    }
}

fn eye(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let Some((has_ball, colors)) = desk.ball else {
        return;
    };
    list.push(Setting::Switch {
        label: "Ball",
        more: "An eyeball that turns in the opening. Without one it is a hole.".to_owned(),
        is_on: has_ball,
        act: Action::Ball,
    });
    if has_ball {
        let pupils = [
            (Pupil::Round, "Round"),
            (Pupil::Slit, "Slit"),
            (Pupil::Bar, "Goat"),
        ];
        let pupils = pupils.map(|(pupil, label)| {
            Press::new(label, "", Action::Pupil(pupil)).picked(desk.pupil == Some(pupil))
        });
        list.push(Setting::Choice {
            label: "Pupil",
            options: pupils.into(),
        });
        list.push(Setting::Colors {
            colors: ["Iris", "White"].into_iter().zip(colors).collect(),
            act: |colors| Action::EyeColors([colors[0], colors[1]]),
        });
    }
    if !has_ball {
        let way = |is_socket: bool, label: &str, more: &str| {
            Press::new(label, more, Action::Socket(is_socket)).picked(desk.is_socket == is_socket)
        };
        list.push(Setting::Choice {
            label: "Behind it",
            options: vec![
                way(
                    true,
                    "Round",
                    "A socket that lids bend around, as if the ball was taken out",
                ),
                way(false, "Straight", "A hole that goes straight in"),
            ],
        });
    }
    list.push(hint(
        "Drag its edge to shape it. From the side, that pulls the lid away from the face.",
    ));
}

/// How firm the flesh is at the selected joint.
fn tone(desk: &Desk<'_>) -> Option<Setting> {
    let more = "How firm the flesh is where this joint folds. Soft flesh squashes into rolls. \
                Past the middle it stops the bend, sooner on a thick limb.";
    let slide = Slide::new("Tone", desk.tone?, [0.0, 1.0], Action::Tone);
    Some(Setting::Slide(slide.more(more).between("soft", "dense")))
}

/// How deep the skin creases at the selected joint, or on all of the limb.
fn creases(desk: &Desk<'_>) -> Option<Setting> {
    let more = "Lines in the skin where the joint bends: short ones that crowd on the outside \
                like on a knuckle, and deep ones underneath that come around the sides.";
    let slide = Slide::new("Creases", desk.crease?, [0.0, 1.0], Action::Crease);
    Some(Setting::Slide(slide.more(more)))
}

/// What the skin does over the plate in hand.
fn skin(desk: &Desk<'_>, list: &mut Vec<Setting>) {
    let Some(stretches) = desk.skin_stretches else {
        return;
    };
    let choice = |to, label: &str, more: &str| {
        Press::new(label, more, Action::StretchSkin(to)).picked(stretches == to)
    };
    let tent = "Pull it up, and the skin stays over it like a tent.";
    let torn = "Pull it up, and it breaks out through the skin.";
    list.push(Setting::Choice {
        label: "Skin over it",
        options: vec![
            choice(true, "Stretches", tent),
            choice(false, "Tears", torn),
        ],
    });
    if let Some(is_on) = desk.rides {
        list.push(Setting::Switch {
            label: "Rides the joint",
            more: "It stays in front of the joint as that bends, like a kneecap".to_owned(),
            is_on,
            act: Action::Ride,
        });
    }
}

fn play(desk: &Desk<'_>) -> Press {
    let label = if desk.is_playing { "Stop" } else { "Play" };
    let more = desk
        .keymap
        .tell("Watch it move between rest and this pose (`P`)");
    Press::new(label, more, Action::Play)
        .unless(!desk.can_play, "Move a limb first, then watch it go")
}

fn animate(desk: &Desk<'_>) -> Press {
    let is_open = desk.timeline.is_some();
    let more = "Make it move from key pose to key pose, on a timeline (`N`)";
    let more = desk.keymap.tell(more);
    Press::new("Animate", more, Action::Animate(!is_open)).picked(is_open)
}

fn row_press(desk: &Desk<'_>) -> Press {
    let more = "Repeat it along a line that you drag: armor, ribs, spines or teeth";
    Press::new("Row", more, Action::Row(!desk.pulls_row)).picked(desk.pulls_row)
}

fn row(desk: &Desk<'_>) -> Setting {
    Setting::Buttons(vec![row_press(desk)])
}

fn copy(desk: &Desk<'_>) -> Option<Press> {
    let more = "Makes the same on the other side, with all that is on it. From then on the \
                mirror changes both.";
    desk.can_copy
        .then(|| Press::new("Copy to other side", more, Action::CopyAcross))
}

/// What the next drag with Pose does.
fn pulls(desk: &Desk<'_>) -> Vec<Press> {
    let all = [
        (
            Pull::Reach,
            "Pulls",
            "Brings the joint to the pointer, and its limb along. Pinned joints stay put.",
        ),
        (
            Pull::Draw,
            "Draws",
            "Press where the bend should start and draw. All of the limb from there on lies \
             along your line. Zigzag across a leg to wind around it.",
        ),
        (
            Pull::Stretch,
            "Stretches",
            "Pulls the limb longer or shorter in this pose. Its shape at rest stays as it is.",
        ),
        (
            Pull::Crack,
            "Cracks",
            "Bends only the joint before the one you hold, past its limits too. The limits come \
             back when you heal it.",
        ),
    ];
    let all = all.map(|(pull, label, more)| {
        Press::new(label, more, Action::Pull(pull)).picked(desk.pull == pull)
    });
    all.into()
}

/// How the file of a piece is shown: `long_claw` is "Long claw".
pub(crate) fn piece_label(name: &str) -> String {
    let name = name.replace(['_', '-'], " ");
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}
