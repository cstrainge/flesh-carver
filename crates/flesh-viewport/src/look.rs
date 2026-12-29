//! Turning the view, and ways to get back. Nothing in here knows about windows or
//! panels: drags come in as pixels and what comes out is a camera.

use std::f32::consts::{PI, TAU};

use glam::Vec3;

use crate::OrbitCamera;

/// How far a drag goes, in points, before it is clear which way it went.
const CLEAR: f32 = 7.0;
/// How many times longer one way than the other a drag is if it is meant to be straight.
const STRAIGHT: f32 = 1.8;
const STEP: f32 = PI / 12.0;
/// How many views there are to go back to.
const LOOKS: usize = 50;

/// What a turn goes around.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Axis {
    /// The upright one.
    Around,
    /// The level one from left to right, over the top and under.
    Tilt,
    Both,
}

/// A side of the creature to look at. Left and right are its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Face {
    Front,
    Back,
    Left,
    Right,
    Top,
    Under,
}

impl Face {
    pub const ALL: [Self; 6] = [
        Self::Front,
        Self::Back,
        Self::Left,
        Self::Right,
        Self::Top,
        Self::Under,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Front => "Front",
            Self::Back => "Back",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Top => "Top",
            Self::Under => "Under",
        }
    }

    /// From the middle of the creature out to this side.
    pub fn way(self) -> Vec3 {
        match self {
            Self::Front => Vec3::Z,
            Self::Back => -Vec3::Z,
            Self::Left => Vec3::X,
            Self::Right => -Vec3::X,
            Self::Top => Vec3::Y,
            Self::Under => -Vec3::Y,
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::Front => Self::Back,
            Self::Back => Self::Front,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Under,
            Self::Under => Self::Top,
        }
    }

    /// The view of this side, or of the opposite one from a camera that is there already.
    pub fn seen_from(self, camera: &OrbitCamera, around: Vec3) -> OrbitCamera {
        let is_there = camera.axes()[2].dot(self.way()) < -0.995;
        let face = if is_there { self.opposite() } else { self };
        let (yaw, pitch) = match face {
            Self::Front => (0.0, 0.0),
            Self::Back => (PI, 0.0),
            Self::Left => (0.5 * PI, 0.0),
            Self::Right => (-0.5 * PI, 0.0),
            Self::Top => (camera.yaw, OrbitCamera::MAX_PITCH),
            Self::Under => (camera.yaw, -OrbitCamera::MAX_PITCH),
        };
        camera.turned(yaw, pitch, around)
    }
}

/// A drag that turns the view.
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    from: OrbitCamera,
    /// Where the drag was when it was clear which way it goes.
    start: [f32; 2],
    /// Radians for each point.
    pace: f32,
    /// Stays where it is in the image.
    pub around: Vec3,
    /// `None` until it is clear.
    pub axis: Option<Axis>,
}

impl Turn {
    /// Without an axis, the first clear direction of the drag picks one.
    pub fn new(from: OrbitCamera, around: Vec3, pace: f32, axis: Option<Axis>) -> Self {
        Self {
            from,
            start: [0.0; 2],
            pace,
            around,
            axis,
        }
    }

    pub fn from(&self) -> OrbitCamera {
        self.from
    }

    /// The view after a drag this many points right and down from where it began. `snaps`
    /// stops at every 15 degrees.
    pub fn drag(&mut self, [x, y]: [f32; 2], snaps: bool) -> OrbitCamera {
        let axis = match self.axis {
            Some(axis) => axis,
            None if x.hypot(y) < CLEAR => return self.from,
            None => {
                self.start = [x, y];
                let axis = if x.abs() > STRAIGHT * y.abs() {
                    Axis::Around
                } else if y.abs() > STRAIGHT * x.abs() {
                    Axis::Tilt
                } else {
                    Axis::Both
                };
                *self.axis.insert(axis)
            }
        };
        let snap = |angle: f32| match snaps {
            true => (angle / STEP).round() * STEP,
            false => angle,
        };
        let [mut yaw, mut pitch] = [self.from.yaw, self.from.pitch];
        if axis != Axis::Tilt {
            yaw = snap(yaw - (x - self.start[0]) * self.pace);
        }
        if axis != Axis::Around {
            pitch = snap(pitch + (y - self.start[1]) * self.pace);
        }
        self.from.turned(yaw, pitch, self.around)
    }
}

/// Which way a camera looks, in words. For a turn around one axis, only what changes.
pub fn bearing(camera: &OrbitCamera, axis: Option<Axis>) -> String {
    let yaw = camera.yaw.to_degrees().round().rem_euclid(360.0) as i32;
    let around = match yaw {
        0 | 180 | 360 => format!("{}°", yaw % 360),
        1..180 => format!("{yaw}° left"),
        _ => format!("{}° right", 360 - yaw),
    };
    let pitch = camera.pitch.to_degrees().round() as i32;
    let tilt = match pitch {
        0 => "level".to_owned(),
        1.. => format!("{pitch}° above"),
        _ => format!("{}° below", -pitch),
    };
    match axis {
        Some(Axis::Around) => around,
        Some(Axis::Tilt) => tilt,
        _ => format!("{around}, {tilt}"),
    }
}

/// The views to go back to. This has nothing to do with undoing changes to the creature.
#[derive(Debug, Default)]
pub struct Looks(Vec<OrbitCamera>);

impl Looks {
    /// Remembers a view that is about to change.
    pub fn mark(&mut self, camera: OrbitCamera) {
        if self.0.last() == Some(&camera) {
            return;
        }
        if self.0.len() == LOOKS {
            self.0.remove(0);
        }
        self.0.push(camera);
    }

    /// The last one that differs from this.
    pub fn back(&mut self, now: &OrbitCamera) -> Option<OrbitCamera> {
        while let Some(look) = self.0.pop() {
            if look != *now {
                return Some(look);
            }
        }
        None
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Going from one view to another, so that the eye can follow.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: OrbitCamera,
    to: OrbitCamera,
    /// Whether it turns around one point, and which.
    around: Option<Vec3>,
}

impl Glide {
    /// Takes the short way around.
    pub fn new(from: OrbitCamera, mut to: OrbitCamera, around: Option<Vec3>) -> Self {
        to.yaw = from.yaw + (to.yaw - from.yaw + PI).rem_euclid(TAU) - PI;
        Self { from, to, around }
    }

    /// The view at a time from 0 to 1. It starts and ends softly.
    pub fn at(&self, time: f32) -> OrbitCamera {
        if time >= 1.0 {
            return self.to;
        }
        let t = time.max(0.0);
        let t = t * t * (3.0 - 2.0 * t);
        let (from, to) = (&self.from, &self.to);
        let yaw = from.yaw + (to.yaw - from.yaw) * t;
        let pitch = from.pitch + (to.pitch - from.pitch) * t;
        match self.around {
            Some(around) => from.turned(yaw, pitch, around),
            None => OrbitCamera {
                target: from.target.lerp(to.target, t),
                yaw,
                pitch,
                distance: from.distance * (to.distance / from.distance).powf(t),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> OrbitCamera {
        OrbitCamera {
            target: Vec3::new(0.1, 0.5, 0.0),
            yaw: 0.3,
            pitch: 0.2,
            distance: 4.0,
        }
    }

    const HAND: Vec3 = Vec3::new(0.8, 0.9, 0.3);

    fn turn(axis: Option<Axis>) -> Turn {
        Turn::new(camera(), HAND, 0.01, axis)
    }

    #[test]
    fn what_it_turns_around_stays_put_in_the_image() {
        let before = camera().locate(HAND);
        for (axis, by) in [
            (Axis::Around, [150.0, 40.0]),
            (Axis::Tilt, [30.0, -90.0]),
            (Axis::Both, [-400.0, 90.0]),
            // Past the top, where it stops.
            (Axis::Both, [50.0, 4000.0]),
        ] {
            let after = turn(Some(axis)).drag(by, false);
            let at = after.locate(HAND);
            assert!((at[0] - before[0]).abs() + (at[1] - before[1]).abs() < 1e-4);
            assert!((after.eye().distance(HAND) - camera().eye().distance(HAND)).abs() < 1e-4);
            assert_eq!(after.axes()[0].y, 0.0, "the horizon tips over");
            assert!(after.axes()[1].y > 0.0, "it is upside down");
        }
    }

    #[test]
    fn a_straight_drag_keeps_to_one_axis() {
        let mut sideways = turn(None);
        assert_eq!(sideways.drag([3.0, 1.0], false), camera());
        // Nothing jumps once it is clear.
        assert!(
            sideways
                .drag([10.0, 3.0], false)
                .eye()
                .distance(camera().eye())
                < 1e-5
        );
        let after = sideways.drag([60.0, 80.0], false);
        assert_eq!(sideways.axis, Some(Axis::Around));
        assert!((after.yaw - (0.3 - 0.5)).abs() < 1e-5);
        assert_eq!(after.pitch, camera().pitch);

        let mut down = turn(None);
        down.drag([-2.0, 9.0], false);
        assert_eq!(down.axis, Some(Axis::Tilt));
        assert_eq!(down.drag([70.0, 40.0], false).yaw, camera().yaw);

        let mut aslant = turn(None);
        aslant.drag([8.0, 7.0], false);
        assert_eq!(aslant.axis, Some(Axis::Both));
    }

    #[test]
    fn going_back_with_the_hand_goes_back_with_the_view() {
        let mut both = turn(Some(Axis::Both));
        both.drag([300.0, 4000.0], true);
        assert!(both.drag([0.0, 0.0], false).eye().distance(camera().eye()) < 1e-5);
    }

    #[test]
    fn snapping_stops_at_every_15_degrees() {
        let after = turn(Some(Axis::Around)).drag([43.0, 0.0], true);
        let steps = after.yaw / STEP;
        assert!((steps - steps.round()).abs() < 1e-4);
        assert_eq!(after.pitch, camera().pitch, "only what turns snaps");
    }

    #[test]
    fn faces_show_that_side_and_then_the_opposite_one() {
        for face in Face::ALL {
            let there = face.seen_from(&camera(), HAND);
            assert!(there.axes()[2].dot(face.way()) < -0.99, "{face:?}");
            let opposite = face.seen_from(&there, HAND);
            assert!(opposite.axes()[2].dot(face.way()) > 0.99, "{face:?}");
        }
    }

    #[test]
    fn looks_come_back_one_by_one() {
        let mut looks = Looks::default();
        let first = camera();
        let second = first.turned(2.0, 0.0, HAND);
        looks.mark(first);
        looks.mark(first);
        looks.mark(second);
        assert_eq!(looks.back(&second), Some(first));
        assert_eq!(looks.back(&first), None);
    }

    #[test]
    fn glides_take_the_short_way_around() {
        let from = OrbitCamera {
            yaw: 3.0,
            ..camera()
        };
        let to = OrbitCamera { yaw: -3.0, ..from };
        let glide = Glide::new(from, to, None);
        assert!((glide.at(0.5).yaw - PI).abs() < 1e-4);
        assert!(glide.at(0.0).eye().distance(from.eye()) < 1e-4);
        assert!(glide.at(1.0).eye().distance(to.eye()) < 1e-4);
    }

    #[test]
    fn bearings_read_like_words() {
        let camera = OrbitCamera {
            yaw: 27.0_f32.to_radians(),
            pitch: 5.0_f32.to_radians(),
            ..camera()
        };
        assert_eq!(bearing(&camera, None), "27° left, 5° above");
        assert_eq!(bearing(&camera, Some(Axis::Tilt)), "5° above");
        let camera = OrbitCamera {
            yaw: -PI / 2.0,
            pitch: 0.0,
            ..camera
        };
        assert_eq!(bearing(&camera, None), "90° right, level");
    }
}
