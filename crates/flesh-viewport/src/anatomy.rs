use crate::Tool;

/// What a creature is made of, from the inside out.
///
/// What is done to one of these pushes on those around it. The artist can go down to any of
/// them, see [`Studio::set_depth`](crate::Studio::set_depth), and what lies further out is out
/// of the way then.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum Anatomy {
    /// The joints, and how they turn.
    Rig,
    Bones,
    Guts,
    Muscles,
    Cartilage,
    Fat,
    Skin,
    Hair,
    /// The whole creature.
    #[default]
    Clothes,
}

impl Anatomy {
    /// From the inside out.
    pub const ALL: [Self; 9] = [
        Self::Rig,
        Self::Bones,
        Self::Guts,
        Self::Muscles,
        Self::Cartilage,
        Self::Fat,
        Self::Skin,
        Self::Hair,
        Self::Clothes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rig => "Rig",
            Self::Bones => "Bones",
            Self::Guts => "Guts",
            Self::Muscles => "Muscles",
            Self::Cartilage => "Cartilage",
            Self::Fat => "Fat",
            Self::Skin => "Skin",
            Self::Hair => "Hair",
            Self::Clothes => "Clothes",
        }
    }

    /// What to do there, in a sentence.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Rig => "The joints. Pose the creature and set how far each joint goes.",
            Self::Bones => "The hard bones inside. Sculpt them like anything else.",
            Self::Guts => "What fills the belly. There are no tools for it yet.",
            Self::Muscles => "The muscles on the bones.",
            Self::Cartilage => {
                "What gives ears and noses their shape. There are no tools for it yet."
            }
            Self::Fat => "How plump or starved the creature is.",
            Self::Skin => "The outside of the body, with its folds, scars and scales.",
            Self::Hair => "Hair and fur on the skin.",
            Self::Clothes => "The whole creature. There are no tools for clothes yet.",
        }
    }

    /// The next one in, or out.
    pub fn next(self, inward: bool) -> Option<Self> {
        let at = self as usize;
        let to = if inward { at.checked_sub(1)? } else { at + 1 };
        Self::ALL.get(to).copied()
    }

    /// Whether only the bones show there, and none of the flesh on them.
    pub fn is_bare(self) -> bool {
        self <= Self::Bones
    }
}

impl Tool {
    /// The deepest and the outermost that it works on. In between it does too, but for
    /// [`Sculpt`](Self::Sculpt), which has nothing to do on the rig.
    fn reaches(self) -> [Anatomy; 2] {
        let from = match self {
            Self::Duplicate | Self::Select | Self::Pose | Self::Stretch => Anatomy::Rig,
            Self::Sculpt => Anatomy::Bones,
            Self::Muscle => Anatomy::Muscles,
            Self::Fat => Anatomy::Fat,
            Self::Hair => Anatomy::Hair,
            Self::Plug(tool) => tool.about().depth,
            // They start from what the skin looks like.
            Self::Shape
            | Self::Grow
            | Self::Fan
            | Self::Web
            | Self::String
            | Self::Scar
            | Self::Vein
            | Self::Skin
            | Self::Mask
            | Self::Plate
            | Self::Cut
            | Self::Fuse => Anatomy::Skin,
        };
        [from, Anatomy::Clothes]
    }

    /// Whether it does anything when the work is this deep.
    pub fn works_at(self, depth: Anatomy) -> bool {
        let [from, to] = self.reaches();
        (from..=to).contains(&depth)
    }

    /// Where the work goes from `depth` when this tool is taken: as far as it has to, and no
    /// further.
    pub fn nearest(self, depth: Anatomy) -> Anatomy {
        let [from, to] = self.reaches();
        depth.clamp(from, to)
    }
}
