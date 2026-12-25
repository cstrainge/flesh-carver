//! Sphere-traced viewport for FleshCarver.
//!
//! The binary opens a window. The pieces live here so tests can run the same
//! shader without one.

mod camera;
mod demo;
mod renderer;
mod snapshot;
mod studio;

pub use camera::OrbitCamera;
pub use demo::{Hinge, clawed_arm};
pub use renderer::{FIELD_SHADER, Frame, Gpu, Renderer, ScarBuffers, Segment};
pub use snapshot::snapshot;
pub use studio::{Handle, Studio};
