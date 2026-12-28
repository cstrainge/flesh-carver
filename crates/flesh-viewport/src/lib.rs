//! Sphere-traced viewport for FleshCarver.
//!
//! The binary opens a window. The pieces live here so tests can run the same
//! shader without one.

mod camera;
mod clay;
mod demo;
mod fat;
mod muscles;
mod renderer;
mod shape;
mod snapshot;
mod studio;
mod tools;

pub use camera::OrbitCamera;
pub use clay::ClayBuffer;
pub use demo::clawed_arm;
pub use renderer::{
    FIELD_SHADER, Frame, Gpu, MASK_COLORS, PlateBuffers, Renderer, ScarBuffers, Segment,
    head_buffer, web_buffer,
};
pub use snapshot::snapshot;
pub use studio::{
    Brushes, CornerDot, FanKind, Feature, Gizmo, Grip, Handle, HungBeat, HungString, Kind, Knot,
    MaskBrush, MuscleKind, Part, Pull, Room, Strung, Studio, Tied, TurnDial, TurnGrip,
};
pub use tools::{Card, Dial, Icon, Markers, Tool};
