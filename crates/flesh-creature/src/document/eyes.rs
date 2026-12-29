//! Eyes in the creature's file.

use flesh_kernel::{Eye, Pupil, Vec2, Vec3};

use super::{Called, Document, corners, to_nearest, tuple};

impl Document {
    /// Opens an eye in the skin, and returns its name. The one that it comes with does not
    /// matter. Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if it cannot be there.
    pub fn add_eye(&mut self, eye: &Eye, called: Called<'_>) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("eye", called)?;
        let drag = self.start("");
        let plain = Eye {
            sunk: if eye.has_ball || eye.is_socket {
                Eye::SUNK
            } else {
                Eye::HOLE
            },
            depth: 1.0,
            rim: Eye::almond(),
            lids: 2,
            lids_from: std::f32::consts::FRAC_PI_2,
            meet: 0.0,
            has_ball: true,
            is_socket: false,
            lift: Default::default(),
            look: Vec2::ZERO,
            bulge: 0.0,
            iris: Eye::IRIS,
            white: Eye::WHITE,
            ..eye.clone()
        };
        let added = self.eye_lines(eye, &plain).and_then(|lines| {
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
        let lines = self.eye(&eye.name).and_then(|old| {
            let before = self.eye_lines(&old, &old)?;
            let mut lines = self.eye_lines(eye, &old)?;
            // What stays is not written again, or it would be rounded.
            lines.retain(|line| !before.contains(line));
            Some(lines)
        });
        self.set_lines("eye", &eye.name, lines)
    }

    /// Takes an eye out of the creature, as a drag that can still be cancelled. Returns
    /// false if there is none by that name, or if it is inherited.
    pub fn delete_eye(&mut self, name: &str) -> bool {
        self.remove_part(name) && self.eye(name).is_none()
    }

    /// What to write for an eye. What few eyes have is only there if it is not as in `old`.
    fn eye_lines(&mut self, eye: &Eye, old: &Eye) -> Option<Vec<(&'static str, String)>> {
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
        let mut lines = vec![
            ("parent", parent),
            ("toward", tuple(eye.toward)),
            ("size", to_nearest(eye.size, 1e4)),
            ("open", to_nearest(eye.open, 1e2)),
            ("tilt", to_nearest(eye.tilt, 1e2)),
            ("pupil", pupil.to_owned()),
        ];
        let rest = extras(eye).into_iter().zip(extras(old));
        lines.extend(rest.filter(|(new, old)| new != old).map(|(new, _)| new));
        Some(lines)
    }
}

/// The lines that most eyes do without.
fn extras(eye: &Eye) -> [(&'static str, String); 14] {
    let hundredths = |x: f32| to_nearest(x, 1e2);
    [
        ("ball", eye.has_ball.to_string()),
        ("socket", eye.is_socket.to_string()),
        ("rim", corners(&eye.rim)),
        ("lift", lift(&eye.lift)),
        ("sunk", hundredths(eye.sunk)),
        ("depth", hundredths(eye.depth)),
        ("lids", eye.lids.to_string()),
        ("lids_from", hundredths(eye.lids_from)),
        ("meet", hundredths(eye.meet)),
        ("look_front", hundredths(eye.look.x)),
        ("look_up", hundredths(eye.look.y)),
        ("bulge", hundredths(eye.bulge)),
        ("iris", color(eye.iris)),
        ("white", color(eye.white)),
    ]
}

fn lift(lift: &[f32]) -> String {
    let lift: Vec<String> = lift.iter().map(|lift| to_nearest(*lift, 1e2)).collect();
    format!("[{}]", lift.join(", "))
}

/// A color as on a screen.
pub(super) fn color(light: Vec3) -> String {
    let [r, g, b] = light.to_array().map(|x| {
        let x = x.clamp(0.0, 1.0);
        let shown = if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (shown * 255.0).round() as u8
    });
    format!("#{r:02x}{g:02x}{b:02x}")
}
