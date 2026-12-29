//! Pens and fingers. On Windows a pen is no mouse to winit but a finger that has a pressure,
//! even while it is above the tablet.

use flesh_viewport::hand::Pen;
use winit::event::{Touch, TouchPhase};

#[derive(Default)]
pub struct Touches {
    /// The one that is down. Others are left alone until it is lifted.
    held: Option<u64>,
    /// Whether any of them ever had a pressure. Without one it is a finger, or a pen that
    /// hardly touches.
    has_pressure: bool,
}

/// What a mouse would have done, after it moved there.
#[derive(Debug, PartialEq)]
pub struct Deed {
    pub pen: Option<Pen>,
    /// Whether its button went down or up.
    pub button: Option<bool>,
}

impl Touches {
    /// `None` if it means nothing.
    pub fn follow(&mut self, touch: &Touch) -> Option<Deed> {
        if self.held.is_some_and(|id| id != touch.id) {
            return None;
        }
        let pressure = touch.force.map(|force| force.normalized() as f32);
        self.has_pressure |= pressure.is_some();
        let button = match touch.phase {
            TouchPhase::Started => Some(true),
            TouchPhase::Moved => None,
            TouchPhase::Ended | TouchPhase::Cancelled => self.held.map(|_| false),
        };
        match button {
            Some(true) => self.held = Some(touch.id),
            Some(false) => self.held = None,
            None => {}
        }
        let pen = self.held.filter(|_| self.has_pressure).map(|_| Pen {
            pressure: Some(pressure.unwrap_or(0.0)),
            is_eraser: false,
        });
        Some(Deed { pen, button })
    }
}

#[cfg(test)]
mod tests {
    use winit::{
        dpi::PhysicalPosition,
        event::{DeviceId, Force},
    };

    use super::*;

    fn touch(id: u64, phase: TouchPhase, force: Option<f64>) -> Touch {
        Touch {
            device_id: DeviceId::dummy(),
            phase,
            location: PhysicalPosition::new(1.0, 2.0),
            force: force.map(Force::Normalized),
            id,
        }
    }

    #[test]
    fn a_pen_hovers_presses_and_lifts() {
        use TouchPhase::{Ended, Moved, Started};
        let mut touches = Touches::default();
        let mut follow = |phase, force| {
            let deed = touches.follow(&touch(1, phase, force)).unwrap();
            (deed.pen.map(|pen| pen.pressure.unwrap()), deed.button)
        };
        assert_eq!(follow(Moved, None), (None, None));
        assert_eq!(follow(Started, Some(0.25)), (Some(0.25), Some(true)));
        assert_eq!(follow(Moved, Some(0.5)), (Some(0.5), None));
        // Hardly there is not the same as a mouse, which presses fully.
        assert_eq!(follow(Moved, None), (Some(0.0), None));
        assert_eq!(follow(Ended, None), (None, Some(false)));
        assert_eq!(follow(Moved, None), (None, None));
    }

    #[test]
    fn only_the_first_finger_counts() {
        use TouchPhase::{Ended, Started};
        let mut touches = Touches::default();
        let first = touches.follow(&touch(1, Started, None)).unwrap();
        assert_eq!((first.pen, first.button), (None, Some(true)));
        assert_eq!(touches.follow(&touch(2, Started, None)), None);
        assert_eq!(touches.follow(&touch(2, Ended, None)), None);
        let last = touches.follow(&touch(1, Ended, None)).unwrap();
        assert_eq!(last.button, Some(false));
    }
}
