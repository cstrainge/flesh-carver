//! Skin between limbs that is there already: how far out it goes, how thick and how hollow.

use std::sync::Arc;

use flesh_kernel::{JointId, Root, Vec3, Web, mirrored};

use super::{Dial, Studio, faces::Pull};
use crate::OrbitCamera;

/// The least of a limb that skin is on.
const LEAST: f32 = 0.05;
/// How thick it can be made, relative to how long the limbs are.
const THICKEST: f32 = 0.12;

/// How far to either side of the hand the edge of a frill comes along, in places on it.
const SPREAD: f32 = 1.8;
/// As high as the slider makes a frill, relative to how long it is.
const HIGHEST: f32 = 1.5;
/// As low as that slider goes, relative to how high it can go. With nothing left of a frill, its
/// shape would be gone.
const LOWEST: f32 = 0.01;
/// Skin that is held closer to its foot than this, relative to how far out it goes, moves as
/// if it was held here.
const LOWEST_HOLD: f32 = 0.4;

/// Skin that is being pulled further out.
pub(super) struct WebGrab {
    from: Web,
    pull: WebPull,
}

enum WebPull {
    Reach {
        pull: Pull,
        /// How far out each side was, and how much of the pull it gets.
        from: [f32; 2],
        shares: [f32; 2],
    },
    /// The free edge of a frill.
    Edge {
        /// Where the hand took hold, which way it faced, and which place on the edge that is.
        hit: Vec3,
        facing: Vec3,
        at: f32,
        /// How much the edge moves for each step of the hand.
        lever: f32,
    },
}

/// The way along a limb from where a side of some skin starts: pieces of bones, and how long
/// each is.
struct Path(Vec<(Arc<str>, [f32; 2], f32)>);

impl Path {
    fn length(&self) -> f32 {
        self.0.iter().map(|(.., length)| length).sum()
    }

    fn reach(&self, spot: &Root) -> f32 {
        let mut reach = 0.0;
        for (home, [from, to], length) in &self.0 {
            if *home == spot.home {
                let way = to - from;
                let share = match way.abs() > 1e-6 {
                    true => (spot.along - from) / way,
                    false => 0.0,
                };
                return reach + length * share.clamp(0.0, 1.0);
            }
            reach += length;
        }
        reach
    }

    fn at(&self, reach: f32) -> Option<Root> {
        let mut left = reach;
        let is_there = |length: f32| length > 1e-6;
        let last = self.0.iter().rposition(|(.., length)| is_there(*length))?;
        for (i, (home, [from, to], length)) in self.0.iter().enumerate() {
            if is_there(*length) && (left <= *length || i == last) {
                let along = from + (to - from) * (left / length).clamp(0.0, 1.0);
                return Some(Root::on(home.clone(), along));
            }
            left -= length;
        }
        None
    }
}

/// The same skin with sides that both end at its free edge. For skin that hangs from a limb
/// those are the ways to either end of that edge. Done twice, it is as before.
fn upright(web: &Web) -> Web {
    let mut web = web.clone();
    if let ([a0, a1], [b0, b1], true) = (&web.sides[0][..], &web.sides[1][..], web.hangs) {
        let sides = [[a0, b0], [a1, b1]];
        web.sides = sides.map(|side| side.map(Root::clone).to_vec());
    }
    web
}

/// How far out both sides go, in shares of their limbs. One that ends where it starts has no
/// say.
fn mean(shares: [f32; 2], paths: [&Path; 2]) -> f32 {
    let has_say = paths.map(|path| f32::from(path.length() > 1e-6));
    let sum: f32 = shares
        .iter()
        .zip(has_say)
        .map(|(share, own)| share * own)
        .sum();
    sum / has_say.iter().sum::<f32>().max(1.0)
}

impl Studio {
    /// Takes one in hand by name.
    #[cfg(test)]
    pub(crate) fn tune_this_web(&mut self, name: &str) {
        self.web_in_hand = Some(name.into());
    }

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

    /// The bones that a side of some skin goes along, and from there on to the end of the limb.
    fn path(&self, web: &Web, side: &[Root]) -> Option<Path> {
        let limb = |joint: JointId| {
            let name = self.armature.name(joint);
            name.split('.').next().unwrap_or_default().to_owned()
        };
        let at = |joint: JointId| self.armature.joint_at_rest(joint).position;
        let whole = |home: &str| {
            self.flesh()
                .part(home)
                .map_or(0.0, |part| part.rest.length())
        };
        let start = side.first()?;
        let mut last = self.armature.find(&start.home)?;
        let mut is_back = false;
        let mut path = Vec::new();
        if web.hangs || !Web::follows(side) {
            // Along all of it first, whatever limbs it crosses.
            let way = self.armature.way_between(start, side.last()?)?;
            let count = way.len();
            for (i, (home, [from, mut to])) in way.into_iter().enumerate() {
                if i + 1 == count {
                    last = self.armature.find(&home)?;
                    is_back = to < from;
                    to = if is_back { 0.0 } else { 1.0 };
                }
                let length = whole(&home) * (to - from).abs();
                path.push((home, [from, to], length));
            }
        } else {
            let length = whole(&start.home) * (1.0 - start.along).max(0.0);
            path.push((start.home.clone(), [start.along, 1.0], length));
        }
        let first = last;
        for (joint, _) in self.armature.joints(&self.pose) {
            let is_next = self.armature.parent_of(joint) == Some(last);
            if !is_back && is_next && limb(joint) == limb(first) {
                let length = at(joint).distance(at(last));
                path.push((self.armature.name(joint).into(), [0.0, 1.0], length));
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
        let Some(posed) = self.flesh().web_at(hit) else {
            return false;
        };
        let name = posed.web.clone();
        let [u, v] = posed.panel.coords(hit);
        let mut webs = self.armature.webs().iter();
        let Some(web) = webs.find(|web| web.name == name).map(upright) else {
            return false;
        };
        let pull = if posed.is_frill {
            let mut pieces = self.flesh().webs().iter().filter(|piece| piece.web == name);
            let piece = pieces.position(|piece| std::ptr::eq(piece, posed));
            WebPull::Edge {
                hit,
                facing: camera.axes()[2],
                at: piece.unwrap_or(0) as f32 + u,
                lever: 1.0 / v.max(LOWEST_HOLD),
            }
        } else {
            let out = posed.panel.point(u, 1.0) - posed.panel.point(u, 0.0);
            let reach = |side: &Vec<Root>| Some(self.path(&web, side)?.reach(side.last()?));
            let own = self.flesh.webs().iter().filter(|piece| piece.web == name);
            let strips = 1 + own.map(|piece| piece.strip).max().unwrap_or(0);
            let u = (posed.strip as f32 + u) / strips as f32;
            let [Some(a), Some(b)] = web.sides.each_ref().map(reach) else {
                return false;
            };
            // In the middle both sides come along, and at a limb only that one.
            let shares = match self.is_across(&web) {
                true => [1.0; 2],
                false => [2.0 * (1.0 - u), 2.0 * u].map(|share| share.min(1.0)),
            };
            WebPull::Reach {
                pull: Pull::along(camera, hit, out.normalize_or(Vec3::Y)),
                from: [a, b],
                shares,
            }
        };
        self.web_in_hand = Some(name);
        self.take_hold(WebGrab { from: web, pull });
        true
    }

    /// Whether it lies across the middle of the body, so that its sides mirror each other.
    fn is_across(&self, web: &Web) -> bool {
        let twin = self.armature.twin(&web.sides[0][0].home);
        self.mirror && twin.as_ref() == Some(&web.sides[1][0].home)
    }

    pub fn web_drag(&mut self, origin: Vec3, ray: Vec3) {
        let Some(WebGrab { from, pull }) = self.in_hand.take::<WebGrab>() else {
            return;
        };
        match &pull {
            WebPull::Reach {
                pull,
                from: reach,
                shares,
            } => {
                if let Some(by) = pull.by(origin, ray) {
                    let to = [0, 1].map(|i| reach[i] + by * shares[i]);
                    self.change_web(|web, paths| {
                        web.sides.clone_from(&from.sides);
                        spread(web, paths, to);
                    });
                }
            }
            WebPull::Edge {
                hit,
                facing,
                at,
                lever,
            } => {
                let ahead = (*hit - origin).dot(*facing) / ray.dot(*facing);
                let by = (origin + ray * ahead - *hit) * *lever;
                if ahead > 0.0 && by.is_finite() {
                    let edge = (0..).zip(&from.sides[1]).map(|(i, spot)| {
                        let off = ((i as f32 - at) / SPREAD).clamp(-1.0, 1.0);
                        let share = (1.0 - off * off).powi(2);
                        let turn = spot.seats(self.flesh()).map(|[_, posed]| posed.turn);
                        let by = turn.unwrap_or_default().inverse() * by;
                        Root {
                            offset: spot.offset + by * share,
                            ..spot.clone()
                        }
                    });
                    let edge = edge.collect();
                    self.change_web(|web, _| web.sides = [from.sides[0].clone(), edge]);
                }
            }
        }
        self.take_hold(WebGrab { from, pull });
    }

    /// Lets go of skin or of its dials, as one step to undo.
    pub fn web_release(&mut self) {
        self.in_hand.take::<WebGrab>();
        self.drop_joint();
    }

    pub fn web_dials(&self) -> Vec<Dial> {
        let Some(web) = self.picked_web().map(upright) else {
            return Vec::new();
        };
        let web = &web;
        let [Some(a), Some(b)] = web.sides.each_ref().map(|side| self.path(web, side)) else {
            return Vec::new();
        };
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let out = if web.is_free() {
            let high = highest(web);
            let most = HIGHEST * a.reach(&web.sides[0][web.sides[0].len() - 1]);
            let most = most.max(high).max(1e-3);
            dial("Height", high, [(LOWEST * most).min(high), most])
        } else {
            let share = |path: &Path, side: &[Root]| {
                let end = side.last().map_or(0.0, |end| path.reach(end));
                end / path.length().max(1e-6)
            };
            let shares = [share(&a, &web.sides[0]), share(&b, &web.sides[1])];
            let reach = mean(shares, [&a, &b]);
            dial("Reach", reach, [LEAST, 1.0])
        };
        let [thin, thick] = Web::THICKNESS;
        let long = a.length().max(b.length());
        let thick = (THICKEST * long)
            .max(web.thickness)
            .clamp(2.0 * thin, thick);
        vec![
            out,
            dial("Scalloped", web.hollow, [0.0, 1.0]),
            dial("Thickness", web.thickness, [thin, thick]),
        ]
    }

    /// Finish with [`web_release`](Self::web_release). Returns false if the creature's file
    /// keeps it from changing.
    pub fn set_web_dial(&mut self, index: usize, value: f32) -> bool {
        // As they were when the hand took hold of the dial.
        let sides = self.grab.as_ref().and_then(|grab| {
            let mut webs = grab.before.armature.webs().iter();
            let web = webs.find(|web| Some(&web.name) == self.web_in_hand.as_ref())?;
            Some(upright(web).sides)
        });
        self.change_web(|web, paths| match index {
            0 => {
                if let Some(sides) = sides {
                    web.sides = sides;
                }
                if web.is_free() {
                    let high = highest(web).max(1e-6);
                    let foot = &web.sides[0];
                    let most = HIGHEST * paths[0].reach(&foot[foot.len() - 1]);
                    let factor = value.max((LOWEST * most).min(high)) / high;
                    let [foot, edge] = &mut web.sides;
                    for (foot, edge) in foot.iter().zip(edge) {
                        edge.offset = foot.offset + (edge.offset - foot.offset) * factor;
                    }
                    return;
                }
                let share = |i: usize| {
                    let end = web.sides[i].last().map_or(0.0, |end| paths[i].reach(end));
                    end / paths[i].length().max(1e-6)
                };
                let shares = [share(0), share(1)];
                let mean = mean(shares, [&paths[0], &paths[1]]).clamp(1e-3, 1.0 - 1e-3);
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
        let Some(mut web) = self.picked_web().map(upright) else {
            return false;
        };
        let [Some(a), Some(b)] = web.sides.each_ref().map(|side| self.path(&web, side)) else {
            return false;
        };
        // One in the middle has to stay its own mirror image.
        let is_middle = self.mirror && self.is_in_middle(&web);
        change(&mut web, &[a, b]);
        web = upright(&web);
        if is_middle {
            center(&mut web);
        }
        let twin = self.other(&web.name).and_then(|name| {
            let twin = web.twin(&self.armature)?;
            // Its sides may be the other way around there.
            let mut webs = self.armature.webs().iter();
            let now = webs.find(|web| web.name == name)?;
            let [a, b] = twin.sides;
            let is_same = web.is_free() || web.hangs || now.sides[0][0].home == a[0].home;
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

    /// Whether a frill runs along the middle of the body, so that it is its own twin.
    pub(super) fn is_in_middle(&self, web: &Web) -> bool {
        let is_middle = |spot: &Root| self.armature.twin(&spot.home).as_ref() == Some(&spot.home);
        web.is_free()
            && web.sides.iter().flatten().all(is_middle)
            && web.twin(&self.armature).is_none()
    }

    /// Lines around the skin that is selected.
    pub fn web_marks(&self) -> Vec<Vec<Vec3>> {
        let Some(name) = self.picked_web_name() else {
            return Vec::new();
        };
        let twin = self.other(&name);
        let around = |name: &str| {
            let panels = self.flesh().webs().iter().filter(|web| *web.web == *name);
            let panels: Vec<_> = panels.map(|web| &web.panel).collect();
            let steps = |n: usize| (0..=n).map(move |i| i as f32 / n as f32);
            // Along the edge, and back along the foot.
            if self
                .flesh
                .webs()
                .iter()
                .any(|web| *web.web == *name && web.is_frill)
            {
                let line = |v: f32| {
                    let panels = panels.iter();
                    panels.flat_map(move |panel| steps(6).map(move |u| panel.point(u, v)))
                };
                let foot: Vec<_> = line(0.0).collect();
                let back = foot.iter().rev().copied().chain(line(1.0).next());
                return line(1.0).chain(back).collect();
            }
            let own = self.flesh.webs().iter().filter(|web| *web.web == *name);
            let strips = 1 + own.map(|web| web.strip).max().unwrap_or(0);
            let long = (panels.len() / strips).max(1);
            let up = panels.iter().take(long);
            let up = up.flat_map(|panel| [0.0, 1.0].map(|v| panel.point(0.0, v)));
            let edge = panels.iter().skip(long - 1).step_by(long);
            let edge = edge.flat_map(|panel| steps(12).map(|u| panel.point(u, 1.0)));
            let down = panels.iter().rev().take(long);
            let down = down.flat_map(|panel| [1.0, 0.0].map(|v| panel.point(1.0, v)));
            // Along the limb that it hangs from, back to where it began.
            let back = panels.iter().step_by(long).rev();
            let back = back.map(|panel| panel.point(0.0, 0.0));
            up.chain(edge).chain(down).chain(back).collect()
        };
        [Some(name), twin]
            .into_iter()
            .flatten()
            .map(|name| around(&name))
            .collect()
    }
}

/// Moves the free ends of both sides out this far. Places before that come along.
fn spread(web: &mut Web, paths: &[Path; 2], to: [f32; 2]) {
    for (side, (path, to)) in web.sides.iter_mut().zip(paths.iter().zip(to)) {
        let length = path.length();
        let now = side.last().map_or(0.0, |end| path.reach(end));
        let factor = to.clamp(LEAST * length, length) / now.max(1e-6);
        for spot in side.iter_mut().skip(1) {
            if let Some(there) = path.at(path.reach(spot) * factor) {
                let offset = spot.offset;
                *spot = Root { offset, ..there };
            }
        }
    }
}

/// Puts a frill right in the middle of the body.
pub(super) fn center(web: &mut Web) {
    for spot in web.sides.iter_mut().flatten() {
        spot.offset = 0.5 * (spot.offset + mirrored(spot.offset));
    }
}

/// How far out a frill goes where it goes out the furthest.
fn highest(web: &Web) -> f32 {
    let [foot, edge] = &web.sides;
    let high = foot
        .iter()
        .zip(edge)
        .map(|(a, b)| a.offset.distance(b.offset));
    high.fold(0.0, f32::max)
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
        let mut webs = studio.flesh.webs().iter();
        let last = webs.rfind(|web| *web.web == *name).unwrap();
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
