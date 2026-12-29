//! New limbs that grow along a line drawn in space: horns, tentacles, vines, tails.

use flesh_kernel::Vec3;

use super::{Bud, Grab, Studio};

/// What a drag with the Grow tool does while its key is held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Growth {
    /// Pulls a piece of limb out to the pointer.
    #[default]
    Pull,
    /// Grows a limb along the way that the pointer goes.
    Draw,
}

/// What a drawn limb is like.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Drawn {
    /// How many limbs twist around each other like a rope.
    pub strands: u32,
    /// How far it coils around the line, in its thickness. Zero runs along the line.
    pub coil: f32,
    /// How thick the tip is, relative to the start.
    pub tip: f32,
}

impl Default for Drawn {
    fn default() -> Self {
        Self {
            strands: 1,
            coil: 0.0,
            tip: 0.4,
        }
    }
}

impl Drawn {
    pub const STRANDS: [f32; 2] = [1.0, 5.0];
    pub const COIL: [f32; 2] = [0.0, 4.0];
    pub const TIP: [f32; 2] = [0.05, 1.0];

    /// Whether it leaves the line, and so is never the same on both sides.
    pub(super) fn winds(&self) -> bool {
        self.strands > 1 || self.coil >= LEAST_COIL
    }

    /// How thick one strand is and how far from the line it runs, relative to how thick all
    /// of it would be without coils. The strands of a rope touch.
    fn strand(&self) -> [f32; 2] {
        let coil = if self.coil >= LEAST_COIL {
            self.coil
        } else {
            0.0
        };
        if self.strands < 2 {
            return [1.0, coil];
        }
        let between = 1.0 / (std::f32::consts::PI / self.strands as f32).sin();
        let thick = 1.0 / (1.0 + between);
        [thick, thick * between.max(coil)]
    }

    /// How far all of it reaches from the line.
    pub(super) fn reach(&self) -> f32 {
        let [thick, away] = self.strand();
        thick + away
    }
}

/// Coils that are closer than this are none.
const LEAST_COIL: f32 = 0.2;
/// How far a coil gets with each turn, for each strand in its thickness.
const PITCH: f32 = 3.0;
/// The same for a rope, which is laid less steeply.
const LAY: f32 = 4.0;
/// How far a limb may cut a corner of the line, relative to its thickness. More than this shows
/// as corners.
const OFF: f32 = 0.1;
/// The same for the strands of a rope, which hide the corners of each other.
const OFF_IN_ROPE: f32 = 0.2;
/// How close together its joints can be, and how far apart so that it can still be bent.
const APART: [f32; 2] = [1.2, 6.0];
/// How many joints one drag makes at most, because each one makes the creature slower. What would
/// take more is laid more loosely.
const MOST_JOINTS: usize = 72;
/// How much more loosely with each try.
const LOOSER: f32 = 1.12;
/// How loose coils get before they get corners as well.
const LOOSE_COIL: f32 = 4.0;
const TRIES: usize = 24;

/// A limb to grow: where from, and where its joints go without the one that it starts at.
pub(super) struct NewLimb {
    pub(super) bud: Bud,
    pub(super) joints: Vec<Vec3>,
}

/// The limbs along what was drawn. `None` while the line is too short for any.
pub(super) fn strands(grab: &Grab, bud: Bud, drawn: Drawn) -> Option<Vec<NewLimb>> {
    let radius = bud.radius * grab.thicker;
    let places = grab.line.as_ref()?.places();
    let [thick, away] = drawn.strand();
    let count = drawn.strands.max(1);
    let lay = |loose: f32| -> Vec<Vec<Vec3>> {
        let joints = (0..count).map(|i| {
            let turn = std::f32::consts::TAU * i as f32 / count as f32;
            let size = [thick, away].map(|by| by * radius);
            if drawn.winds() {
                let is_rope = drawn.coil < LEAST_COIL;
                let off = if is_rope { OFF_IN_ROPE } else { OFF };
                let line = wound(&places, drawn, size, turn, loose);
                spaced(&line, size[0], off * (loose / LOOSE_COIL).max(1.0))
            } else {
                spaced(&places, size[0], OFF * loose)
            }
        });
        joints.collect()
    };
    let is_light =
        |limbs: &Vec<Vec<Vec3>>| limbs.iter().map(Vec::len).sum::<usize>() <= MOST_JOINTS;
    let mut loose = 1.0;
    let mut limbs = lay(loose);
    for _ in 0..TRIES {
        if is_light(&limbs) {
            break;
        }
        loose *= LOOSER;
        limbs = lay(loose);
    }
    let grown = limbs.into_iter().map(|joints| {
        let bud = Bud {
            radius: bud.radius * thick,
            // Several cannot all go on from the end of one.
            extend: bud.extend && drawn.strands < 2,
            ..bud
        };
        (!joints.is_empty()).then_some(NewLimb { bud, joints })
    });
    grown.collect()
}

/// A line that goes around another one, a certain distance away. It gets further with each turn
/// the more `loose` it is.
fn wound(line: &[Vec3], drawn: Drawn, [thick, away]: [f32; 2], turn: f32, loose: f32) -> Vec<Vec3> {
    let steps = line.windows(2).map(|pair| pair[0].distance(pair[1]));
    let long = steps.sum::<f32>().max(1e-6);
    let pitch = match drawn.coil >= LEAST_COIL {
        true => PITCH,
        false => LAY,
    };
    let pitch = loose * pitch * thick * drawn.strands as f32;
    let mut out = vec![line[0]];
    let (mut gone, mut turn) = (0.0, turn);
    let mut side: Option<Vec3> = None;
    for pair in line.windows(2) {
        let way = pair[1] - pair[0];
        let (step, along) = (way.length(), way.normalize_or_zero());
        if along == Vec3::ZERO {
            continue;
        }
        // It turns along with the line, and not around it.
        let before = side.unwrap_or_else(|| along.any_orthonormal_vector());
        let x = before
            .reject_from_normalized(along)
            .try_normalize()
            .unwrap_or_else(|| along.any_orthonormal_vector());
        side = Some(x);
        let y = along.cross(x);
        let parts = (step / pitch / 0.05).ceil().max(1.0);
        for i in 1..=parts as usize {
            gone += step / parts;
            let thin = 1.0 + (drawn.tip - 1.0) * gone / long;
            turn += std::f32::consts::TAU * step / parts / (pitch * thin);
            // Out of one place in the flesh.
            let open = (gone / (1.5 * (thick + away))).min(1.0);
            let far = away * thin * open * (2.0 - open);
            let at = pair[0] + way * (i as f32 / parts);
            out.push(at + (x * turn.cos() + y * turn.sin()) * far);
        }
    }
    out
}

/// As few places on a line as it takes to follow it, without the first. They may
/// be `cut` off it, relative to the radius.
fn spaced(line: &[Vec3], radius: f32, cut: f32) -> Vec<Vec3> {
    let [close, far] = APART.map(|apart| apart * radius * (cut / OFF).max(1.0));
    let cut = cut * radius;
    let Some(end) = line.last().copied() else {
        return Vec::new();
    };
    let mut joints = Vec::new();
    let mut from = 0;
    while from + 1 < line.len() {
        // As far as a straight bone stays on the line.
        let is_near = |to: &usize| {
            let long = line[from].distance(line[*to]);
            let between = &line[from + 1..*to];
            let is_on = |p: &Vec3| off(*p, line[from], line[*to]) < cut;
            long < close || long < far && between.iter().all(is_on)
        };
        let next = (from + 1..line.len()).take_while(is_near).last();
        from = next.unwrap_or(from + 1);
        joints.push(line[from]);
    }
    // What is left over at the end is no bone of its own.
    let before = joints.iter().rev().nth(1).copied().unwrap_or(line[0]);
    if joints
        .last()
        .is_some_and(|last| last.distance(before) < close)
    {
        joints.pop();
        if let Some(last) = joints.last_mut() {
            *last = end;
        }
    }
    joints
}

/// How far a point is from a piece of line.
fn off(p: Vec3, from: Vec3, to: Vec3) -> f32 {
    let along = to - from;
    let t = (p - from).dot(along) / along.length_squared().max(1e-12);
    p.distance(from + along * t.clamp(0.0, 1.0))
}

impl Studio {
    /// What the next new limb grows along.
    pub fn growth(&self) -> Growth {
        self.growth
    }

    pub fn set_growth(&mut self, growth: Growth) {
        self.growth = growth;
    }

    /// What the next drawn limb is like.
    pub fn drawn(&self) -> Drawn {
        self.drawn
    }

    pub fn set_drawn(&mut self, drawn: Drawn) {
        let within = |value: f32, [least, most]: [f32; 2]| value.clamp(least, most);
        self.drawn = Drawn {
            strands: within(drawn.strands as f32, Drawn::STRANDS) as u32,
            coil: within(drawn.coil, Drawn::COIL),
            tip: within(drawn.tip, Drawn::TIP),
        };
    }
}
