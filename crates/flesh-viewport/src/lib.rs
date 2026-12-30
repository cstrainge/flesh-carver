//! FleshCarver without its window.
//!
//! [`App`](app::App) does what the artist asks for, [`desk`] says what there is to show, and
//! [`Renderer`] draws the creature. The crate `flesh-carver` puts a window around them.

mod anatomy;
pub mod app;
pub mod ball;
pub mod base_clay;
mod bench;
mod camera;
mod change;
mod clay;
pub mod colors;
mod coming;
pub mod commands;
mod deed;
mod demo;
pub mod desk;
mod drift;
pub mod export;
pub mod expressions;
pub use flesh_kernel::Veins;
pub use flesh_mesh::{Print, Size};
pub mod engines;
mod fat;
pub mod find;
pub mod godot;
mod ground;
mod hair;
mod hair_picture;
pub mod hair_strips;
pub mod hand;
pub mod help;
mod hide;
pub mod keymap;
mod larder;
mod later;
pub mod launch;
mod light;
mod look;
mod map;
pub mod marks;
mod muscles;
mod one_side;
mod outside;
mod overlay;
mod pace;
pub mod page;
mod paper;
pub mod place;
pub mod plain;
pub mod plugged;
pub mod portrait;
pub mod prefabs;
pub mod prefs;
pub mod recovery;
mod renderer;
pub mod settings;
mod shape;
pub mod shelf;
mod size;
mod sliders;
mod slim;
mod small;
mod snapshot;
mod strips;
mod studio;
mod tint;
mod tools;
pub mod trip;
pub mod unity;
pub mod unreal;
pub mod watch;

pub use anatomy::Anatomy;
pub use bench::{Report, bench};
pub use camera::OrbitCamera;
pub use change::Change;
pub use clay::ClayBuffer;
pub use coming::Coming;
pub use deed::Deed;
pub use demo::{clawed_arm, dragon, fat_ogre, many_knees};
pub use drift::MovedSkin;
pub use ground::Ground;
pub use hair::Lock;
pub use light::Light;
pub use look::{Axis, Face, Glide, Looks, Turn, bearing};
pub use map::SpaceMap;
pub use pace::Pace;
pub use renderer::{
    FIELD_SHADER, Frame, Gpu, LOST, MASK_COLORS, PlateBuffers, Renderer, ScarBuffers, Segment,
    head_buffer, hide_buffer, web_buffer,
};
pub use small::Small;
pub use snapshot::{SNAPSHOT, pixels, save_image, snapshot};
pub use studio::{
    BoneDial, Brushes, CornerDot, Drawn, FaceDial, FacePart, Feature, Gizmo, Grip, Growth, HairWay,
    Handle, HideLook, HideZone, HungBeat, HungString, Kind, Knot, KnotKind, MaskBrush, MuscleHold,
    MuscleKind, OwnSlider, Part, Pull, Pulled, Room, Stop, Strung, Studio, Tied, TurnDial,
    TurnGrip,
};
pub use tools::{Card, Dial, Icon, Markers, Outside, PlugTool, Tab, Tool};
