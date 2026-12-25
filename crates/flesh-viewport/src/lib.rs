//! Sphere-traced viewport for FleshCarver.
//!
//! The binary opens a window. The pieces live here so tests can run the same
//! shader without one.

mod camera;
mod demo;
mod renderer;
mod snapshot;

pub use camera::OrbitCamera;
pub use demo::clawed_arm;
pub use renderer::{FIELD_SHADER, Frame, Gpu, Renderer, Segment};
pub use snapshot::snapshot;
