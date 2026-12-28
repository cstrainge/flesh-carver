//! Sphere-traced viewport for FleshCarver.
//!
//! The binary opens a window. The pieces live here so tests can run the same
//! shader without one.

mod bench;
mod camera;
mod change;
mod clay;
mod coming;
mod demo;
mod fat;
mod ground;
mod hair;
mod larder;
mod look;
mod map;
mod muscles;
mod pace;
mod renderer;
mod shape;
mod snapshot;
mod studio;
mod tools;

pub use bench::{Report, bench};
pub use camera::OrbitCamera;
pub use change::Change;
pub use clay::ClayBuffer;
pub use coming::Coming;
pub use demo::clawed_arm;
pub use ground::Ground;
pub use hair::Lock;
pub use look::{Axis, Face, Glide, Looks, Turn, bearing};
pub use map::SpaceMap;
pub use pace::Pace;
pub use renderer::{
    FIELD_SHADER, Frame, Gpu, MASK_COLORS, PlateBuffers, Renderer, ScarBuffers, Segment,
    head_buffer, web_buffer,
};
pub use snapshot::{SNAPSHOT, pixels, snapshot};
pub use studio::{
    Brushes, CornerDot, Feature, Gizmo, Grip, Handle, HungBeat, HungString, Kind, Knot, MaskBrush,
    MuscleKind, OwnSlider, Part, Pull, Room, Strung, Studio, Tied, TurnDial, TurnGrip,
};
pub use tools::{Card, Dial, Icon, Markers, Tool};
