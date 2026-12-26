//! Turns creatures into meshes for other tools: quads that loop around the limbs, a
//! skeleton with weights, and lighter versions for when they are far away.
//!
//! It only looks at the finished surface, so whatever shapes the flesh is exported:
//!
//! 1. `dense`: a fine triangle mesh, just to measure on.
//! 2. `flow`: a height that rises evenly from one tip of the creature to all others. Its
//!    level lines run around the limbs.
//! 3. `limbs`: where those lines split and join, the creature falls apart into tubes.
//! 4. `cage`: every tube gets rows of quads, closer together where it bends, and tubes
//!    meet in seams with as few odd corners as there can be. That is the lightest version.
//!    Cutting all of its quads in four gives the next.
mod cage;
mod dense;
mod fbx;
mod flow;
mod iron;
mod limbs;
mod model;
mod obj;
mod surface;
mod twins;

pub use cage::{Density, Mesh, MeshError, mesh};
pub use fbx::write_fbx;
pub use model::{Joint, Model, Piece, Shape};
pub use obj::write_obj;
pub use surface::Surface;
