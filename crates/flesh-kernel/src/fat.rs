//! How bony or plump a creature is.
//!
//! Fat lies over the muscles and under the skin. Without it the flesh between the
//! joints sinks in, and the joints, the muscles and whatever is under the skin stand
//! out. With a lot of it they are buried, and limbs turn into sausages.

/// How much thicker flesh gets at a joint, and how much more than that halfway between
/// two joints, relative to how thick it is there. The first of each is for the boniest
/// creature and the second for the plumpest.
const JOINT: [f32; 2] = [-0.25, 0.5];
const MIDDLE: [f32; 2] = [-0.36, 0.45];
/// The least of a limb without room between its joints, like one step of a curve, that
/// is left.
const SHORT: f32 = 0.62;
/// How long a bone is, relative to the thickness of its ends put together, when there
/// starts to be room between them, and when there is enough.
const ROOM: [f32; 2] = [0.9, 2.2];
/// The core of a limb with muscles, and the muscles.
const CORE: [f32; 2] = [-0.4, 2.0];
const MUSCLE: [f32; 2] = [-0.18, 0.1];
/// How broadly muscles melt into their limb.
const MUSCLE_SOFTNESS: [f32; 2] = [-0.5, 2.0];
/// How high flesh is squeezed out of a closing joint.
const ROLL: [f32; 2] = [-0.6, 0.15];
/// How much sooner that starts, as the cosine of the angle.
const EARLY: f32 = 0.6;
/// How deep the fat is over what lies under the skin, relative to the limb.
const COVER: f32 = 0.6;

/// From -1, skin and bones, to 1, as plump as it gets. At 0 the flesh is as it was
/// shaped.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Fat(pub f32);

impl Fat {
    fn scale(self, [bony, plump]: [f32; 2]) -> f32 {
        1.0 + self.more([bony, plump])
    }

    fn more(self, [bony, plump]: [f32; 2]) -> f32 {
        (-self.0).max(0.0) * bony + self.0.max(0.0) * plump
    }

    /// How much room there is between two joints for flesh to swell or sink, from 0
    /// to 1.
    pub fn room(length: f32, radii: [f32; 2]) -> f32 {
        let [least, enough] = ROOM;
        let ratio = length / (radii[0] + radii[1]);
        let t = ((ratio - least) / (enough - least)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Thickness of a joint, relative to its own. `room` is that of the roomiest bone
    /// it is on. Without any, the joint changes as much as what is between others.
    pub fn joint(self, room: f32) -> f32 {
        let all = [SHORT - 1.0, JOINT[1] + MIDDLE[1]];
        self.scale([0, 1].map(|i| all[i] + (JOINT[i] - all[i]) * room))
    }

    /// How much thicker a bone gets halfway, given its ends as they were.
    pub fn swell(self, room: f32, radii: [f32; 2]) -> f32 {
        0.5 * (radii[0] + radii[1]) * room * self.more(MIDDLE)
    }

    pub fn core(self) -> f32 {
        self.scale(CORE)
    }

    pub fn muscle(self) -> f32 {
        self.scale(MUSCLE)
    }

    pub fn muscle_softness(self) -> f32 {
        self.scale(MUSCLE_SOFTNESS)
    }

    pub fn roll(self) -> f32 {
        self.scale(ROLL)
    }

    /// The cosine of the angle between the sides of a joint where they start to squeeze.
    pub fn squeeze_start(self) -> f32 {
        -EARLY * self.0.max(0.0)
    }

    /// How deep a plate lies, in thicknesses, given its depth in a creature that is
    /// neither bony nor plump and the thickness of the limb in plates.
    ///
    /// `bare` is the depth at which nothing holds the skin on it. A plate that is
    /// that far out stays on top of the fat, and thin skin never tears by itself.
    pub fn plate_depth(self, depth: f32, limb: f32, bare: f32) -> f32 {
        if self.0 > 0.0 {
            let under = 1.0 - (depth / bare).clamp(0.0, 1.0);
            depth - self.0 * COVER * limb * under
        } else {
            depth.max(0.0) + depth.min(0.0) * (1.0 + self.0)
        }
    }
}
