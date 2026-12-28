//! Skin between limbs that is there already: how far out it goes, how thick and how hollow.

use std::sync::Arc;

use flesh_kernel::{Hook, JointId, Vec3, Web};

use super::{Dial, Studio, faces::Pull};
use crate::OrbitCamera;

/// The least of a limb that skin is on.
const LEAST: f32 = 0.05;
/// How thick it can be made, relative to how long the limbs are.
const THICKEST: f32 = 0.12;

/// Skin that is being pulled further out.
pub(super) struct WebGrab {
    pull: Pull,
    /// How far out each side was, and how much of the pull it gets.
    from: [f32; 2],
    shares: [f32; 2],
}

/// The way along a limb from where a side of some skin starts: each bone, where on it that
/// is, and how long the rest of the bone is.
struct Path(Vec<(Arc<str>, f32, f32)>);

impl Path {
    fn length(&self) -> f32 {
        self.0.iter().map(|(.., length)| length).sum()
    }

    fn reach(&self, end: &Hook) -> f32 {
        let mut reach = 0.0;
        for (home, start, length) in &self.0 {
            if *home == end.home {
                let share = (end.along - start) / (1.0 - start).max(1e-6);
                return reach + length * share.clamp(0.0, 1.0);
            }
            reach += length;
        }
        reach
    }

    fn at(&self, reach: f32) -> Option<Hook> {
        let mut left = reach;
        let is_there = |length: f32| length > 1e-6;
        let last = self.0.iter().rposition(|(.., length)| is_there(*length))?;
        for (i, (home, start, length)) in self.0.iter().enumerate() {
            if is_there(*length) && (left <= *length || i == last) {
                return Some(Hook {
                    home: home.clone(),
                    along: start + (1.0 - start) * (left / length).clamp(0.0, 1.0),
                });
            }
            left -= length;
        }
        None
    }
}

impl Studio {
    /// Selects the skin under a ray, to tune it. Returns false if there is none.
    pub fn pick_web(&mut self, origin: Vec3, ray: Vec3) -> bool {
        self.web_in_hand = self.web_under(origin, ray);
        self.web_in_hand.is_some()
    }

    fn picked_web(&self) -> Option<&Web> {
        let name = self.web_in_hand.as_ref()?;
        self.armature.webs().iter().find(|web| web.name == *name)
    }

    pub fn picked_web_name(&self) -> Option<Arc<str>> {
        self.picked_web().map(|web| web.name.clone())
    }

    /// The limb that a side of some skin is on, from there to its end.
    fn path(&self, [from, _]: &[Hook; 2]) -> Option<Path> {
        let limb = |joint: JointId| {
            let name = self.armature.name(joint);
            name.split('.').next().unwrap_or_default().to_owned()
        };
        let at = |joint: JointId| self.armature.joint_at_rest(joint).position;
        let first = self.armature.find(&from.home)?;
        let whole = self
            .flesh
            .part(&from.home)
            .map_or(0.0, |part| part.rest.length());
        let start = (1.0 - from.along).max(0.0);
        let mut path = vec![(from.home.clone(), from.along, whole * start)];
        let mut last = first;
        for (joint, _) in self.armature.joints(&self.pose) {
            if self.armature.parent_of(joint) == Some(last) && limb(joint) == limb(first) {
                let length = at(joint).distance(at(last));
                path.push((self.armature.name(joint).into(), 0.0, length));
                last = joint;
            }
        }
        Some(Path(path))
    }

    /// Takes hold of the skin under a ray, to pull it further out or back in. Returns false
    /// if there is none.
    pub fn web_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let Some(hit) = self.seen().raycast(camera.eye(), ray) else {
            return false;
        };
        let Some(posed) = self.flesh.web_at(hit) else {
            return false;
        };
        let name = posed.web.clone();
        let [u, _] = posed.panel.coords(hit);
        let out = posed.panel.point(u, 1.0) - posed.panel.point(u, 0.0);
        let pull = Pull::along(camera, hit, out.normalize_or(Vec3::Y));
        let mut webs = self.armature.webs().iter();
        let Some(web) = webs.find(|web| web.name == name) else {
            return false;
        };
        let reach = |side: &[Hook; 2]| Some(self.path(side)?.reach(&side[1]));
        let [Some(a), Some(b)] = web.sides.each_ref().map(reach) else {
            return false;
        };
        // In the middle both sides come along, and at a limb only that one.
        let shares = match self.is_across(web) {
            true => [1.0; 2],
            false => [2.0 * (1.0 - u), 2.0 * u].map(|share| share.min(1.0)),
        };
        self.web_in_hand = Some(name);
        self.web_grab = Some(WebGrab {
            pull,
            from: [a, b],
            shares,
        });
        true
    }

    /// Whether it lies across the middle of the body, so that its sides mirror each other.
    fn is_across(&self, web: &Web) -> bool {
        let twin = self.armature.twin(&web.sides[0][0].home);
        self.mirror && twin.as_ref() == Some(&web.sides[1][0].home)
    }

    pub fn web_drag(&mut self, origin: Vec3, ray: Vec3) {
        let Some(grab) = &self.web_grab else {
            return;
        };
        let Some(by) = grab.pull.by(origin, ray) else {
            return;
        };
        let to = [0, 1].map(|i| grab.from[i] + by * grab.shares[i]);
        self.change_web(|web, paths| spread(web, paths, to));
    }

    /// Lets go of skin or of its dials, as one step to undo.
    pub fn web_release(&mut self) {
        self.web_grab = None;
        self.drop_joint();
    }

    pub fn web_dials(&self) -> Vec<Dial> {
        let Some(web) = self.picked_web() else {
            return Vec::new();
        };
        let [Some(a), Some(b)] = web.sides.each_ref().map(|side| self.path(side)) else {
            return Vec::new();
        };
        let shares = [a.reach(&web.sides[0][1]), b.reach(&web.sides[1][1])];
        let [a, b] = [a.length(), b.length()];
        let reach = (shares[0] / a.max(1e-6) + shares[1] / b.max(1e-6)) / 2.0;
        let [thin, thick] = Web::THICKNESS;
        let thick = (THICKEST * a.max(b))
            .max(web.thickness)
            .clamp(2.0 * thin, thick);
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        vec![
            dial("Reach", reach, [LEAST, 1.0]),
            dial("Scalloped", web.hollow, [0.0, 1.0]),
            dial("Thickness", web.thickness, [thin, thick]),
        ]
    }

    /// Finish with [`web_release`](Self::web_release). Returns false if the creature's file
    /// keeps it from changing.
    pub fn set_web_dial(&mut self, index: usize, value: f32) -> bool {
        // As they were when the hand took hold of the dial.
        let ends = self.grab.as_ref().and_then(|grab| {
            let mut webs = grab.before.armature.webs().iter();
            let web = webs.find(|web| Some(&web.name) == self.web_in_hand.as_ref())?;
            Some(web.sides.clone())
        });
        self.change_web(|web, paths| match index {
            0 => {
                let ends = ends.as_ref().unwrap_or(&web.sides);
                let share = |i: usize| paths[i].reach(&ends[i][1]) / paths[i].length().max(1e-6);
                let shares = [share(0), share(1)];
                let mean = ((shares[0] + shares[1]) / 2.0).clamp(1e-3, 1.0 - 1e-3);
                // Both get there together, however far apart they are now.
                let to = |i: usize| match value > mean {
                    true => 1.0 - (1.0 - shares[i]) * (1.0 - value) / (1.0 - mean),
                    false => shares[i] * value / mean,
                };
                spread(web, paths, [0, 1].map(|i| to(i) * paths[i].length()));
            }
            1 => web.hollow = value.clamp(0.0, 1.0),
            _ => web.thickness = value.clamp(Web::THICKNESS[0], Web::THICKNESS[1]),
        })
    }

    fn change_web(&mut self, change: impl FnOnce(&mut Web, &[Path; 2])) -> bool {
        let Some(mut web) = self.picked_web().cloned() else {
            return false;
        };
        let [Some(a), Some(b)] = web.sides.each_ref().map(|side| self.path(side)) else {
            return false;
        };
        change(&mut web, &[a, b]);
        let twin = self.other(&web.name).and_then(|name| {
            let twin = web.twin(&self.armature)?;
            // Its sides may be the other way around there.
            let mut webs = self.armature.webs().iter();
            let now = webs.find(|web| web.name == name)?;
            let [a, b] = twin.sides;
            let is_same = now.sides[0][0].home == a[0].home;
            let sides = if is_same { [a, b] } else { [b, a] };
            Some(Web {
                sides,
                name,
                ..twin
            })
        });
        self.hold_all();
        if let Some(document) = &mut self.document {
            if !document.set_web(&web) {
                return false;
            }
            if let Some(twin) = &twin {
                document.also(|document| document.set_web(twin));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            for web in [Some(web), twin].into_iter().flatten() {
                if let Some(now) = self.armature.web_mut(&web.name.clone()) {
                    *now = web;
                }
            }
        }
        self.reshaped();
        true
    }

    /// Lines around the skin that is selected.
    pub fn web_marks(&self) -> Vec<Vec<Vec3>> {
        let Some(name) = self.picked_web_name() else {
            return Vec::new();
        };
        let twin = self.other(&name);
        let around = |name: &str| {
            let panels = self.flesh.webs().iter().filter(|web| *web.web == *name);
            let panels: Vec<_> = panels.map(|web| &web.panel).collect();
            let steps = |n: usize| (0..=n).map(move |i| i as f32 / n as f32);
            let up = panels
                .iter()
                .flat_map(|panel| [0.0, 1.0].map(|v| panel.point(0.0, v)));
            let edge = panels.last().into_iter();
            let edge = edge.flat_map(|panel| steps(12).map(|u| panel.point(u, 1.0)));
            let down = panels.iter().rev();
            let down = down.flat_map(|panel| [1.0, 0.0].map(|v| panel.point(1.0, v)));
            let start = panels.first().map(|panel| panel.point(0.0, 0.0));
            up.chain(edge).chain(down).chain(start).collect()
        };
        [Some(name), twin]
            .into_iter()
            .flatten()
            .map(|name| around(&name))
            .collect()
    }
}

/// Moves the free ends of both sides out this far.
fn spread(web: &mut Web, paths: &[Path; 2], to: [f32; 2]) {
    for i in 0..2 {
        let length = paths[i].length();
        if let Some(end) = paths[i].at(to[i].clamp(LEAST * length, length)) {
            web.sides[i][1] = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    const FIN: &str = "creature fin { anatomy {
        bone spine {
            points = [(0, 0, 0), (0, 1, 0)]
            radius = [0.1, 0.1]
        }
        bone a_left {
            parent = spine.points[1]
            points = [(0.1, 0, 0), (0.4, 0, 0), (0.7, 0, 0)]
            radius = [0.02, 0.02, 0.01]
        }
        bone b_left {
            parent = spine.points[1]
            points = [(0.1, 0.1, 0), (0.4, 0.3, 0), (0.7, 0.5, 0)]
            radius = [0.02, 0.02, 0.01]
        }
        bone a_right {
            parent = spine.points[1]
            points = [(-0.1, 0, 0), (-0.4, 0, 0), (-0.7, 0, 0)]
            radius = [0.02, 0.02, 0.01]
        }
        bone b_right {
            parent = spine.points[1]
            points = [(-0.1, 0.1, 0), (-0.4, 0.3, 0), (-0.7, 0.5, 0)]
            radius = [0.02, 0.02, 0.01]
        }
        tarp skin_left {
            from = [a_left.points[0], a_left.points[1]]
            to = [b_left.points[0], b_left.points[1]]
            thickness = 0.003
            hollow = 0
        }
        tarp skin_right {
            from = [a_right.points[0], a_right.points[1]]
            to = [b_right.points[0], b_right.points[1]]
            thickness = 0.003
            hollow = 0
        }
    } }";

    /// How far out the skin goes along its two limbs, on this side.
    fn reach(studio: &Studio, name: &str) -> [f32; 2] {
        let webs = studio.flesh.webs().iter();
        let last = webs.filter(|web| *web.web == *name).last().unwrap();
        [0.0, 1.0].map(|u| last.panel.point(u, 1.0).x.abs())
    }

    #[test]
    fn skin_from_a_file_can_be_pulled_and_tuned_with_its_twin() {
        let path = std::env::temp_dir().join("flesh-web-edit.flesh");
        std::fs::write(&path, FIN).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let camera = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            ..OrbitCamera::framing(studio.flesh().bounding_sphere())
        };
        let ray = |p: Vec3| {
            let at = camera.locate(p);
            camera.ray(at[0], at[1])
        };
        let before = studio.contents();
        assert!(!studio.web_press(&camera, ray(Vec3::new(0.6, 1.2, 0.0))));

        // Right next to one limb, mostly that side comes along.
        let hold = Vec3::new(0.36, 1.03, 0.0);
        assert!(studio.web_press(&camera, ray(hold)));
        for i in 1..=4 {
            studio.web_drag(camera.eye(), ray(hold + Vec3::X * 0.05 * i as f32));
        }
        studio.web_release();
        let [a, b] = reach(&studio, "skin_left");
        assert!(a > 0.55 && b < 0.5, "{a} {b}");
        for (left, right) in [a, b].into_iter().zip(reach(&studio, "skin_right")) {
            assert!((left - right).abs() < 1e-3);
        }

        for (index, value) in [(0, 1.0), (1, 0.6), (2, 0.01)] {
            assert!(studio.set_web_dial(index, value));
            studio.web_release();
            let now = studio.web_dials()[index].value;
            assert!((now - value).abs() < 0.01, "{index}: {now}");
        }
        assert!(
            reach(&studio, "skin_right")
                .iter()
                .all(|x| (x - 0.7).abs() < 1e-3)
        );

        // It says the same in the file, and each of them is one step back.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.webs(), studio.armature.webs());
        for _ in 0..4 {
            assert!(studio.can_undo());
            studio.undo();
        }
        assert!(!studio.can_undo());
        assert_eq!(studio.contents(), before);
    }
}
