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

/// How far a limb may cut a corner of the line, relative to its thickness.
const OFF: f32 = 0.1;
/// How close together its joints can be, and how far apart so that it can still be bent.
const APART: [f32; 2] = [1.2, 6.0];

/// Where the joints of a drawn limb go, without the one that it starts at. `None` while the
/// line is too short for a limb.
pub(super) fn joints(grab: &Grab, bud: Bud) -> Option<Vec<Vec3>> {
    let radius = bud.radius * grab.thicker;
    let places = grab.line.as_ref()?.places();
    let joints = spaced(&places, radius);
    (!joints.is_empty()).then_some(joints)
}

/// As few places on a line as it takes to follow it, without the first.
fn spaced(line: &[Vec3], radius: f32) -> Vec<Vec3> {
    let [close, far] = APART.map(|apart| apart * radius);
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
            let is_on = |p: &Vec3| off(*p, line[from], line[*to]) < OFF * radius;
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
}
