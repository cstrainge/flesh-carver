use std::sync::{Mutex, PoisonError};

use crate::Anatomy;

/// What the hand on the table does.
///
/// One tool is picked at a time, and a drag on the creature always does what that
/// tool says. To add a tool, add it here with its [`Card`] and say in the
/// window's `App::press` what a drag with it does. The bar draws itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Tool {
    /// Picks parts, and moves, turns, sizes and reshapes them.
    Select,
    /// Poses the creature: the limb turns at its joints, like a real one.
    #[default]
    Pose,
    /// Reshapes the body: the bones at the joint grow and shrink.
    Stretch,
    /// Makes the body wide, flat, deep or narrow.
    Shape,
    /// Pulls new limbs out of the body.
    Grow,
    /// Pulls hands, paws, hoofs, fins and wings out of the body.
    Fan,
    /// Pulls thin skin out of a line that was drawn on the body.
    Web,
    /// Puts muscles on limbs.
    Muscle,
    /// Makes the whole creature bonier or plumper.
    Fat,
    /// Makes plates move when something else does, or by themselves.
    String,
    /// Carves scars into the skin.
    Scar,
    /// Pushes the flesh around like clay.
    Sculpt,
    /// Dresses the creature in scales, bark and the like.
    Skin,
    /// Grows veins under the skin.
    Vein,
    /// Paints masks for other programs, which change nothing about the shape.
    Mask,
    /// Pulls locks of hair out of the skin.
    Hair,
    /// Puts hard pieces in the body: plates of bone, and ribs.
    Plate,
    /// Takes limbs, plates and scars off.
    Cut,
    /// Melts limbs together that would only touch.
    Fuse,
    /// Makes limbs like one that is done.
    Duplicate,
    /// One that a plugin brings along.
    Plug(PlugTool),
}

/// All that is known about a tool of a plugin.
#[derive(Debug)]
pub struct Outside {
    /// With the name of the plugin in front.
    pub id: String,
    pub label: String,
    pub hint: String,
    /// Its help card, in Markdown.
    pub help: String,
    pub icon: Icon,
    pub tab: Tab,
    pub key: Option<char>,
    pub markers: Markers,
    /// The deepest that it works on.
    pub depth: Anatomy,
}

/// A tool of a plugin. What it is about stays in memory as long as the program runs, so that it
/// is as easy to hand around as the others.
#[derive(Clone, Copy, Debug)]
pub struct PlugTool(&'static Outside);

static OUTSIDE: Mutex<Vec<&'static Outside>> = Mutex::new(Vec::new());

impl PlugTool {
    /// The latest with this name counts.
    pub fn new(about: Outside) -> Self {
        let about: &'static Outside = Box::leak(Box::new(about));
        let mut all = OUTSIDE.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|one| one.id != about.id);
        all.push(about);
        Self(about)
    }

    pub fn about(self) -> &'static Outside {
        self.0
    }
}

impl PartialEq for PlugTool {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Eq for PlugTool {}

impl serde::Serialize for PlugTool {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&self.0.id)
    }
}

impl<'de> serde::Deserialize<'de> for PlugTool {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let id = String::deserialize(from)?;
        let all = OUTSIDE.lock().unwrap_or_else(PoisonError::into_inner);
        let found = all.iter().find(|one| one.id == id).copied();
        let missing = || serde::de::Error::custom(format!("the tool {id} is not installed"));
        found.map(Self).ok_or_else(missing)
    }
}

/// The kinds of tools, each a tab on the bar.
///
/// Opening one only changes what is listed, never the tool in hand or what is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tab {
    Select,
    Grow,
    Shape,
    Sculpt,
    Move,
}

impl Tab {
    /// In the order of the bar.
    pub const ALL: [Self; 5] = [
        Self::Select,
        Self::Grow,
        Self::Shape,
        Self::Sculpt,
        Self::Move,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Grow => "Grow",
            Self::Shape => "Shape",
            Self::Sculpt => "Sculpt",
            Self::Move => "Move",
        }
    }
}

/// How a tool looks on the bar.
pub struct Card {
    pub label: &'static str,
    /// What to do with it, in a sentence or two.
    pub hint: &'static str,
    pub icon: Icon,
}

/// Lines and dots on a square of 24 by 24, with y down.
#[derive(Clone, Copy, Debug)]
pub struct Icon {
    pub lines: &'static [&'static [[f32; 2]]],
    pub dots: &'static [[f32; 2]],
}

/// The marks that show where the joints are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Markers {
    Rings,
    Squares,
    Pluses,
    None,
}

/// A hint that starts with the key that makes something new.
macro_rules! hold_hint {
    ($rest:literal) => {
        if cfg!(target_os = "macos") {
            concat!("Hold Cmd and ", $rest)
        } else {
            concat!("Hold Ctrl and ", $rest)
        }
    };
}

const MUSCLE_HINT: &str = hold_hint!(
    "drag to make a muscle. Without it, dots move its ends and slide its bulge, the diamond \
     bends it, the square makes it thicker, the bar wider, and arrows move all of it."
);

const WEB_HINT: &str = hold_hint!(
    "draw a line on the skin. Then drag the line and a web comes out of it. Let go on another \
     limb to hang it there, or in the open for a fin."
);

const GROW_HINT: &str = hold_hint!(
    "drag out of the body to pull a new limb from it, or from the end of a limb to add to it. \
     Space leaves a joint on the way. Without it, a drag moves the joint it starts on."
);

const PLATE_HINT: &str = hold_hint!(
    "draw a shape on the skin, and it fills in with bone. Without it, drag a plate down to push \
     it under the skin, or up to pull it out. Its dots reshape it."
);

const HAIR_HINT: &str = hold_hint!(
    "drag out of the skin to pull a lock of hair from it: a mane, a beard, a whisker. Without it, \
     click a lock to pick it, then drag its dots to move or bend it. Hold Shift and drag over hair \
     to comb it, or choose Paint on the right to grow whole patches."
);

const PIECE_HINT: &str = hold_hint!(
    "drag a hand, a claw or any piece you kept out of the body. Scroll while you pull for more \
     bones, or to turn a claw. Without it, pull one finger aside, or the skin out for more web."
);

const STRING_HINT: &str = hold_hint!(
    "drag from a joint or a heart across plates, and they move with it. Without it, slide the \
     bead for how much. Past the middle they do the opposite. To show a plate where it belongs, \
     pose the creature or click the heart, and drag the plate there."
);

const VEIN_HINT: &str = if cfg!(target_os = "macos") {
    "Press Grow veins on the right. Drag a vein to bend it, or click it and press Delete. Hold \
     Cmd and drag to draw one."
} else {
    "Press Grow veins on the right. Drag a vein to bend it, or click it and press Delete. Hold \
     Ctrl and drag to draw one."
};

impl Tool {
    /// Those that are part of the program, in the order of the bar. See
    /// [`Desk::tools`](crate::desk::Desk::tools) for all that there are.
    pub const ALL: [Self; 20] = [
        Self::Select,
        Self::Sculpt,
        Self::Pose,
        Self::Stretch,
        Self::Shape,
        Self::Grow,
        Self::Fan,
        Self::Web,
        Self::Muscle,
        Self::Fat,
        Self::Skin,
        Self::Plate,
        Self::String,
        Self::Scar,
        Self::Vein,
        Self::Hair,
        Self::Mask,
        Self::Cut,
        Self::Fuse,
        Self::Duplicate,
    ];

    /// The tab that has it.
    pub fn tab(self) -> Tab {
        match self {
            Self::Select | Self::Cut | Self::Fuse | Self::Duplicate => Tab::Select,
            Self::Grow | Self::Fan | Self::Web | Self::Muscle | Self::Plate | Self::Hair => {
                Tab::Grow
            }
            Self::Stretch | Self::Shape | Self::Fat => Tab::Shape,
            Self::Sculpt | Self::Scar | Self::Vein | Self::Mask | Self::Skin => Tab::Sculpt,
            Self::Pose | Self::String => Tab::Move,
            Self::Plug(tool) => tool.about().tab,
        }
    }

    /// The key that picks it. One from a plugin may have none.
    pub fn key(self) -> Option<char> {
        Some(match self {
            Self::Select => '1',
            Self::Pose => '2',
            Self::Stretch => '3',
            Self::Shape => '4',
            Self::Grow => '5',
            Self::Muscle => '6',
            Self::Fat => '7',
            Self::Plate => '8',
            Self::String => '9',
            // On the keyboard, 0 comes after 9.
            Self::Scar => '0',
            Self::Cut => 'X',
            Self::Fuse => 'F',
            Self::Fan => 'H',
            Self::Web => 'W',
            Self::Sculpt => 'S',
            Self::Skin => 'D',
            Self::Vein => 'J',
            Self::Mask => 'K',
            Self::Hair => 'A',
            Self::Duplicate => 'E',
            Self::Plug(tool) => return tool.about().key,
        })
    }

    pub fn card(self) -> Card {
        match self {
            Self::Plug(tool) => {
                let about = tool.about();
                Card {
                    label: &about.label,
                    hint: &about.hint,
                    icon: about.icon,
                }
            }
            Self::Select => Card {
                label: "Select",
                hint: "Click a part, then drag it over the body. The arrows, ring and square \
                       do one thing at a time. Drag a plate's dots to reshape it. Drop \
                       one on the next to remove it, or on one across to cut the plate.",
                icon: Icon {
                    lines: &[&[
                        [6.0, 3.0],
                        [6.0, 19.0],
                        [10.5, 15.0],
                        [13.5, 21.0],
                        [16.0, 20.0],
                        [13.0, 14.0],
                        [19.0, 14.0],
                        [6.0, 3.0],
                    ]],
                    dots: &[],
                },
            },
            Self::Pose => Card {
                label: "Pose",
                hint: "Drag a part to swing it, or a ring to bring the whole limb.",
                icon: Icon {
                    lines: &[
                        &[[4.0, 21.0], [8.0, 10.0], [19.0, 14.0]],
                        &[[13.0, 4.0], [18.0, 5.0], [21.0, 9.0]],
                    ],
                    dots: &[[8.0, 10.0]],
                },
            },
            Self::Stretch => Card {
                label: "Stretch",
                hint: "Drag any part of the body to pull it into shape.",
                icon: Icon {
                    lines: &[
                        &[[3.0, 12.0], [21.0, 12.0]],
                        &[[7.0, 7.0], [3.0, 12.0], [7.0, 17.0]],
                        &[[17.0, 7.0], [21.0, 12.0], [17.0, 17.0]],
                    ],
                    dots: &[[12.0, 12.0]],
                },
            },
            Self::Shape => Card {
                label: "Shape",
                hint: "Pull the side of a body to make it wider, or its front to make it \
                       deeper. Push it in to go the other way. On a head, pull the brow, \
                       cheeks, jaw or snout.",
                icon: Icon {
                    lines: &[
                        &[
                            [5.0, 4.0],
                            [19.0, 4.0],
                            [20.0, 9.0],
                            [16.0, 14.0],
                            [17.5, 21.0],
                            [6.5, 21.0],
                            [8.0, 14.0],
                            [4.0, 9.0],
                            [5.0, 4.0],
                        ],
                        &[[9.0, 9.0], [15.0, 9.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Grow => Card {
                label: "Grow",
                hint: GROW_HINT,
                icon: Icon {
                    lines: &[
                        &[
                            [2.0, 21.0],
                            [6.0, 17.0],
                            [12.0, 15.0],
                            [18.0, 17.0],
                            [22.0, 21.0],
                        ],
                        &[[12.0, 15.0], [12.0, 3.0]],
                        &[[8.0, 7.0], [12.0, 3.0], [16.0, 7.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Fan => Card {
                label: "Pieces",
                hint: PIECE_HINT,
                icon: Icon {
                    lines: &[
                        &[[12.0, 21.0], [2.5, 11.0]],
                        &[[12.0, 21.0], [7.0, 4.5]],
                        &[[12.0, 21.0], [17.0, 4.5]],
                        &[[12.0, 21.0], [21.5, 11.0]],
                        &[
                            [2.5, 11.0],
                            [6.5, 9.5],
                            [7.0, 4.5],
                            [12.0, 7.5],
                            [17.0, 4.5],
                            [17.5, 9.5],
                            [21.5, 11.0],
                        ],
                    ],
                    dots: &[],
                },
            },
            Self::Web => Card {
                label: "Web",
                hint: WEB_HINT,
                icon: Icon {
                    lines: &[
                        &[[5.0, 21.0], [3.0, 3.0]],
                        &[[5.0, 21.0], [21.0, 11.0]],
                        &[[3.0, 3.0], [8.0, 9.5], [14.0, 11.5], [21.0, 11.0]],
                        &[[4.0, 12.0], [8.0, 14.5], [12.5, 16.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Muscle => Card {
                label: "Muscle",
                hint: MUSCLE_HINT,
                icon: Icon {
                    lines: &[
                        &[[2.0, 17.0], [22.0, 17.0]],
                        &[
                            [3.0, 17.0],
                            [6.0, 12.0],
                            [9.5, 8.0],
                            [13.0, 7.0],
                            [16.5, 9.0],
                            [19.0, 13.0],
                            [21.0, 17.0],
                        ],
                        &[[9.0, 13.0], [12.0, 11.0], [15.0, 13.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Fat => Card {
                label: "Fat",
                hint: "Drag the skin outward for a plumper creature, or inward for a bonier one.",
                icon: Icon {
                    lines: &[&[
                        [9.0, 3.0],
                        [8.5, 7.0],
                        [4.5, 11.0],
                        [3.0, 15.5],
                        [5.0, 19.5],
                        [9.0, 21.5],
                        [15.0, 21.5],
                        [19.0, 19.5],
                        [21.0, 15.5],
                        [19.5, 11.0],
                        [15.5, 7.0],
                        [15.0, 3.0],
                    ]],
                    dots: &[[12.0, 16.0]],
                },
            },
            Self::Plate => Card {
                label: "Plate",
                hint: PLATE_HINT,
                icon: Icon {
                    lines: &[
                        &[
                            [5.0, 6.0],
                            [13.0, 3.0],
                            [20.0, 7.0],
                            [18.0, 15.0],
                            [11.0, 21.0],
                            [6.0, 15.0],
                            [5.0, 6.0],
                        ],
                        &[[8.0, 9.0], [16.0, 8.0]],
                    ],
                    dots: &[],
                },
            },
            Self::String => Card {
                label: "String",
                hint: STRING_HINT,
                icon: Icon {
                    lines: &[&[
                        [4.0, 5.0],
                        [6.0, 12.0],
                        [10.0, 17.0],
                        [15.0, 18.0],
                        [20.0, 15.0],
                    ]],
                    dots: &[[4.0, 5.0], [11.5, 17.5], [20.0, 15.0]],
                },
            },
            Self::Scar => Card {
                label: "Scar",
                hint: "Drag over the skin for an old scar, or with Alt for a fresh gash. Carves plates too.",
                icon: Icon {
                    lines: &[
                        &[[4.0, 20.0], [20.0, 4.0]],
                        &[[5.0, 13.0], [11.0, 19.0]],
                        &[[9.0, 9.0], [15.0, 15.0]],
                        &[[13.0, 5.0], [19.0, 11.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Cut => Card {
                label: "Cut",
                hint: "Click a limb to chop it off, a muscle, plate or string to pull it out, \
                       or a scar to wipe it away. Hair comes off right where you click. Whatever is crossed out will go.",
                icon: Icon {
                    lines: &[&[[6.0, 6.0], [21.0, 17.0]], &[[6.0, 18.0], [21.0, 7.0]]],
                    dots: &[[5.0, 5.0], [5.0, 19.0]],
                },
            },
            Self::Sculpt => Card {
                label: "Sculpt",
                hint: "Drag on the creature to add clay right there. Hold Shift to smooth, or Alt \
                       to do the opposite. The ring shows which.",
                icon: Icon {
                    lines: &[
                        &[[20.0, 3.0], [11.0, 12.0]],
                        &[
                            [11.0, 12.0],
                            [7.5, 12.0],
                            [5.0, 15.0],
                            [8.5, 18.5],
                            [12.0, 16.0],
                            [11.0, 12.0],
                        ],
                        &[[2.0, 21.0], [8.0, 21.0], [14.0, 20.0], [22.0, 21.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Skin => Card {
                label: "Skin",
                hint: "Pick a look, and the whole creature wears it. Click a limb first to \
                       dress only that one. Click it again to go back to all.",
                icon: Icon {
                    lines: &[
                        &[
                            [3.0, 6.0],
                            [3.0, 10.0],
                            [7.5, 13.0],
                            [12.0, 10.0],
                            [12.0, 6.0],
                        ],
                        &[
                            [12.0, 6.0],
                            [12.0, 10.0],
                            [16.5, 13.0],
                            [21.0, 10.0],
                            [21.0, 6.0],
                        ],
                        &[
                            [7.5, 13.0],
                            [7.5, 17.0],
                            [12.0, 20.0],
                            [16.5, 17.0],
                            [16.5, 13.0],
                        ],
                    ],
                    dots: &[],
                },
            },
            Self::Mask => Card {
                label: "Mask",
                hint: "Paint where something special goes, like glow or escaping mist. Hold Alt \
                       to wipe it off. Export turns every mask into a texture for other programs.",
                icon: Icon {
                    lines: &[
                        &[
                            [4.0, 5.0],
                            [12.0, 7.0],
                            [20.0, 5.0],
                            [20.0, 13.0],
                            [16.0, 19.0],
                            [12.0, 21.0],
                            [8.0, 19.0],
                            [4.0, 13.0],
                            [4.0, 5.0],
                        ],
                        &[[7.0, 11.0], [10.0, 12.0]],
                        &[[14.0, 12.0], [17.0, 11.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Vein => Card {
                label: "Veins",
                hint: VEIN_HINT,
                icon: Icon {
                    lines: &[
                        &[
                            [4.0, 21.0],
                            [8.0, 16.0],
                            [9.0, 11.0],
                            [13.0, 7.0],
                            [14.0, 2.0],
                        ],
                        &[[8.0, 16.0], [13.0, 15.0], [16.0, 11.0], [21.0, 9.0]],
                        &[[13.0, 15.0], [17.0, 17.0], [18.0, 21.0]],
                        &[[9.0, 11.0], [6.0, 8.0], [5.0, 3.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Hair => Card {
                label: "Hair",
                hint: HAIR_HINT,
                icon: Icon {
                    lines: &[
                        &[[2.0, 6.0], [8.0, 4.0], [16.0, 4.0], [22.0, 6.0]],
                        &[[7.0, 4.5], [5.0, 10.0], [7.0, 15.0], [5.0, 21.0]],
                        &[[12.0, 4.0], [10.5, 10.0], [13.0, 15.0], [11.5, 21.0]],
                        &[[17.0, 4.5], [16.0, 10.0], [19.0, 15.0], [18.0, 21.0]],
                    ],
                    dots: &[],
                },
            },
            Self::Duplicate => Card {
                label: "Duplicate",
                hint: "Click the limb that is done, then Shift-click the others. They get all that \
                       you made on it, each at its own size.",
                icon: Icon {
                    lines: &[
                        &[[3.0, 3.0], [6.0, 12.0], [4.0, 21.0]],
                        &[[13.0, 7.0], [15.0, 13.0], [13.5, 19.0]],
                        &[[19.0, 10.0], [20.5, 14.0], [19.5, 18.0]],
                    ],
                    dots: &[[6.0, 12.0], [15.0, 13.0], [20.5, 14.0]],
                },
            },
            Self::Fuse => Card {
                label: "Fuse",
                hint: "Click a mark where two parts touch, and their flesh melts together. \
                       Click it again and they come apart.",
                icon: Icon {
                    lines: &[&[
                        [12.0, 8.5],
                        [9.5, 6.0],
                        [6.0, 6.0],
                        [3.0, 9.0],
                        [2.0, 12.0],
                        [3.0, 15.0],
                        [6.0, 18.0],
                        [9.5, 18.0],
                        [12.0, 15.5],
                        [14.5, 18.0],
                        [18.0, 18.0],
                        [21.0, 15.0],
                        [22.0, 12.0],
                        [21.0, 9.0],
                        [18.0, 6.0],
                        [14.5, 6.0],
                        [12.0, 8.5],
                    ]],
                    dots: &[],
                },
            },
        }
    }

    /// The marks on the joints while this tool is in hand.
    pub fn markers(self) -> Markers {
        match self {
            Self::Pose | Self::String | Self::Muscle => Markers::Rings,
            Self::Select | Self::Stretch | Self::Cut => Markers::Squares,
            Self::Grow => Markers::Pluses,
            Self::Shape
            | Self::Fan
            | Self::Web
            | Self::Fat
            | Self::Skin
            | Self::Plate
            | Self::Scar
            | Self::Sculpt
            | Self::Vein
            | Self::Mask
            | Self::Hair
            | Self::Fuse
            | Self::Duplicate => Markers::None,
            Self::Plug(tool) => tool.about().markers,
        }
    }
}

/// Something about the selected part that can be tuned with a slider.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    pub label: String,
    pub value: f32,
    pub range: [f32; 2],
}
