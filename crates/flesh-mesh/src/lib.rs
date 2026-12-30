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
//! 5. `finer`: where the shape is too fine for them, such as in a face, quads are cut in nine,
//!    with odd ones around that lead back to the large ones.
//! 6. `iron`: what folded over in a narrow crease is pulled flat and laid down again.
//!
//! Most of that only has to be about right, so `quick` measures the surface once on a grid.
//!
//! `lids` cuts holes for the eyes and sews in rings of quads that end at the lids. `lips` does
//! the same for mouths, and lays a palate and a floor inside.
//!
//! `webs` adds the skin of fins and wings in straight rows, from limb to limb. Its edges are
//! hidden in the flesh of those. Limbs that are too thin for anything but to carry it are
//! tubes of their own (`ribs`).
//!
//! On a mirrored creature only one side is made, and the other copies it (`twins`). Plates
//! need none of this, because their shape is known: `sheet` lays their quads like tiles.
//!
//! `unwrap` cuts the skin into islands along lines that hardly show, `flatten` lays them flat
//! with as little stretching as it can, and `pack` puts them next to each other in a square
//! for textures. All versions share that layout, so one set of textures fits them all.
//!
//! `bake` then paints them: every point of a texture is looked up on the real surface, with
//! everything that lies under it.
//!
//! `layers` splits a creature into its bones, whole, and the flesh around them as a closed
//! shell that can be drawn tight, both on the same skeleton.
//!
//! `solid` is something else entirely: one closed solid of triangles with everything that shows,
//! for a resin printer.
//!
//! `bends` finds what bones alone get wrong when a joint bends, and keeps it as shapes
//! that other tools add. `expressions` makes shapes of what faces can do.
mod bake;
mod bends;
mod bits;
mod cage;
mod clips;
mod dense;
mod expressions;
mod fbx;
mod finer;
mod flatten;
mod flow;
mod gltf;
mod iron;
mod layers;
mod lids;
mod limbs;
mod lips;
mod maps;
mod model;
mod obj;
mod pack;
mod pieces;
mod quick;
mod ribs;
mod sheet;
mod solid;
mod strands;
mod strips;
mod surface;
mod through;
mod tint;
mod twins;
mod undercoat;
mod unwrap;
mod webs;
mod weights;

pub use bake::{Coats, Inside, Layer, Texture, bake, size_of};
pub use bends::{Bend, Moves};
pub use cage::{Density, Mesh, MeshError, mesh};
pub use clips::{Clip, JIGGLE, StripBones, Track};
pub use expressions::Face;
pub use fbx::{plain, unreal_file, write_fbx, write_unity_fbx, write_unreal_fbx};
pub use gltf::write_glb;
pub use model::{Joint, Kind, Model, Piece, Role, Shape, Size, Twist};
pub use obj::write_obj;
pub use solid::{Print, Solid};
pub use strands::Strand;
pub use strips::{Hold, StripBone, StripMesh, Strips};
pub use surface::Surface;
pub use tint::{Brick, NODES as BRICK_NODES, Tint};
pub use undercoat::Undercoat;
