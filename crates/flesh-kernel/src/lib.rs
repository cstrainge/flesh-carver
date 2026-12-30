//! FleshCarver's geometry kernel.
//!
//! An [`Armature`] (named joints and the bones between them) compiles into a
//! [`Field`], at rest or in a [`Pose`]. A field is evaluated in a fixed order:
//!
//! 1. Measure each bone live, as a shaped tapered capsule.
//! 2. Subtract that bone's own [`Detail`], looked up in its rest shape.
//! 3. Blend the bones with a polynomial smooth minimum, parents first. Only what is
//!    connected melts together. Where other parts touch, a crease stays between them.
//!    Then hang the skin of each [`Web`] between the bones that hold it.
//! 4. Push the flesh out where joints [`Fold`] shut and where parts touch.
//! 5. Drape that skin over each [`Plate`], or tear it open around one.
//!    Bones that are [`solid`](Bone::solid) are laid in the same way.
//! 6. Subtract the sculpted [`Clay`] from the skin.
//! 7. Subtract the pieces of the [`Pelt`] that lie on it, such as scales.
//! 8. Subtract detail that spans joints, such as [`Scar`]s, from the skin or from
//!    the plates.
//!
//! A [`Mask`] is painted on the same places as the clay. It changes nothing about the shape.
//!
//! The [`Skin`] can hang, ripple and slide over all of that. It only says from where the skin
//! at a place came, and steps 1 to 8 are done there.
//!
//! Voids will follow as step 9. The kernel knows nothing about the GPU. The viewport mirrors [`Field`]
//! into a shader, and its tests check that both sides agree.

mod alike;
mod armature;
mod beat;
mod bend;
mod blend;
mod bond;
mod bones;
mod bony;
mod capsule;
mod capture;
mod clay;
mod contact;
mod contour;
mod crease;
mod distance;
mod eye;
mod fat;
mod feathers;
mod field;
mod floor;
mod fold;
mod force;
mod glide;
mod hair_look;
mod head;
mod heft;
mod hide;
mod lay;
mod lump;
mod mask;
mod memo;
mod mouth;
mod moves;
pub mod noise;
mod one_skin;
mod pad;
mod pattern;
mod pins;
mod plate;
mod press;
mod reach;
mod recipe;
mod row;
mod sac;
mod scar;
mod section;
mod shades;
mod side;
mod skin;
mod snug;
mod solid;
mod stiff;
mod strap;
mod sway;
mod take;
mod tie;
mod tip;
mod tread;
mod tug;
mod turning;
mod veins;
mod web;
mod wound;
mod wring;
mod wrinkle;

pub use alike::{Alike, Echo};
pub use armature::{Armature, ArmatureError, Bone, Follow, Joint, JointId, Pose};
pub use beat::Beat;
pub use bend::{BentBone, bow_between, bow_middle, bow_through};
pub use blend::PaintBlend;
pub use bones::{SegmentBox, resized, segment_name};
pub use capsule::{BoneLine, Bow, Coords, TaperedCapsule, square_front};
pub use capture::CAPTURED;
pub use clay::{
    Between, Brush, CHILDREN, Cell, Clay, Coat, CoatBone, FINER, Heap, NODES, PAGE, PULL, Rises,
    Stack, Survey, Surveyed, TRIES, do_same, quantized,
};
pub use contact::{Meeting, Member};
pub use contour::{Contour, Miter, Shaped};
pub use crease::Crease;
pub use distance::{Blend, Distance, smooth_min};
pub use eye::{Eye, Lid, PosedEye, Pupil, SPOKES as EYE_SPOKES};
pub use feathers::{Feather, FeatherRow, MOST_FEATHERS, Quill};
pub use field::{Around, Detail, Field, Part, Rooting};
pub use floor::Floor;
pub use fold::Fold;
pub use glam::{Mat3, Quat, Vec2, Vec3};
pub use hair_look::HairLook;
pub use head::{Flow, Head, HeadMap, HeadPlace, HeadSpot, PosedHead};
pub use heft::{Heft, Lean, Moment};
pub use hide::{Grain, Hide, Look, MOST_NEAR, Pelt, PosedPelt, Tile, Worn};
pub use lump::Lump;
pub use mask::{
    Cuts, Finish, Mask, PlaceNumber, Places, PosedCuts, PosedMask, Site, Spread, SpreadNumber,
    Within,
};
pub use mouth::{Mouth, Tooth};
pub use moves::{Key, Move, Only, Stance, face_part};
pub use one_skin::{Crook, Hold, OneSkin};
pub use pad::{FatKind, FatNumber, Pad, Smear};
pub use pattern::Pattern;
pub use plate::{Plate, PosedPlate, Seat};
pub use press::Press;
pub use recipe::{GIVEN, Here, Manner, OUT, Recipe, RecipeError, SIZE, TURN};
pub use row::{Row, Spacing, Spot};
pub use sac::{PosedSac, Sac};
pub use scar::{Anchor, Gash, GashNumber, Scar, ScarChunk, ScarPoint, ScarRelief, Strand};
pub use section::CrossSection;
pub use shades::{Shades, Stuff, light, shown};
pub use side::{Side, mirrored, mirrored_turn, twin_name};
pub use skin::{Drift, Skin};
pub use solid::Form;
pub use stiff::{Stiff, StiffNow, StiffPatch};
pub use strap::{Bend, Bulge, Root, Strap};
pub use sway::Sway;
pub use take::Take;
pub use tie::{Lesson, Shift, Tie};
pub use tip::{Stamp, Tip, TipNumber};
pub use tug::{Expression, Lip, PosedTug, Tug};
pub use turning::{Hinge, Turning};
pub use veins::{Ground, Veins};
pub use web::{Panel, Web, WebPanel};
