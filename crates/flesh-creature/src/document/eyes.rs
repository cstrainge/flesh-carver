//! Eyes in the creature's file.

use flesh_kernel::{Eye, Pupil};

use super::{Called, Document, to_nearest, tuple};

impl Document {
    /// Opens an eye in the skin, and returns its name. The one that it comes with does not
    /// matter. Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if it cannot be there.
    pub fn add_eye(&mut self, eye: &Eye, called: Called<'_>) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("eye", called)?;
        let drag = self.start("");
        let added = self.eye_lines(eye).and_then(|lines| {
            self.add_block("eye", &name, &lines)?;
            self.eye(&name)
        });
        if added.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        added.map(|_| name)
    }

    fn eye(&self, name: &str) -> Option<Eye> {
        let armature = self.build().armature?;
        let mut eyes = armature.eyes().iter();
        eyes.find(|eye| &*eye.name == name).cloned()
    }

    /// Changes an eye to `eye`, which has the same name, as a move in a drag. Returns false
    /// if there is no such eye.
    pub fn set_eye(&mut self, eye: &Eye) -> bool {
        let is_there = self.eye(&eye.name).is_some();
        let lines = self.eye_lines(eye).filter(|_| is_there);
        self.set_lines("eye", &eye.name, lines)
    }

    /// Takes an eye out of the creature, as a drag that can still be cancelled. Returns
    /// false if there is none by that name, or if it is inherited.
    pub fn delete_eye(&mut self, name: &str) -> bool {
        self.remove_part(name) && self.eye(name).is_none()
    }

    fn eye_lines(&mut self, eye: &Eye) -> Option<Vec<(&'static str, String)>> {
        let field = self.build().armature?.compile().ok()?;
        let drag = self.drag.take().unwrap_or_else(|| self.start(&eye.name));
        let seat = self.seat_on(&field, &drag, &eye.home, eye.along);
        self.drag = Some(drag);
        let (parent, ..) = seat?;
        let pupil = match eye.pupil {
            Pupil::Round => "round",
            Pupil::Slit => "slit",
            Pupil::Bar => "bar",
        };
        Some(vec![
            ("parent", parent),
            ("toward", tuple(eye.toward)),
            ("size", to_nearest(eye.size, 1e4)),
            ("open", to_nearest(eye.open, 1e2)),
            ("tilt", to_nearest(eye.tilt, 1e2)),
            ("pupil", pupil.to_owned()),
        ])
    }
}
