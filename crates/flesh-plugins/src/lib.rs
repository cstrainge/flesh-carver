//! An experiment: tools and commands for Flesh Carver in TypeScript, run by Deno's crates.
//!
//! Every plugin runs in a process of its own, which is this same program with
//! [`HOST_FLAG`]. It can only ask for things, and [`Plugin`] passes what it asks on to
//! whoever has the creature.

mod engine;
mod host;
mod manifest;

pub use engine::{HOST_FLAG, serve};
pub use host::{Plugin, Step, Way};
pub use manifest::{Input, Kind, Manifest, Offer};
