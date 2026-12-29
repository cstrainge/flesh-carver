//! Webs that are pulled out of a line: draw it on the skin, then drag it.
//!
//! What comes out depends on where the line is and where the hand goes. A line that dips from
//! one limb to another fills in between them. One that is let go on another limb is hung up
//! there. Anything else is a frill, whose edge is where the hand let go.

use std::sync::Arc;

use flesh_creature::Called;
use flesh_kernel::{Armature, Field, Quat, Root, Side, Vec2, Vec3, Web};

use super::{Body, Change, Studio, webs::center};
use crate::OrbitCamera;

/// A web that is not in the creature yet. No part can have a name like it.
const NEW: &str = "a new web";
/// And the one for the other side of the body.
const NEW_TWIN: &str = "the twin of a new web";
/// Points of a line are at least this far apart, relative to the creature.
const STEP: f32 = 0.002;
/// Shorter lines are clicks.
const SHORTEST: f32 = 0.01;
/// How deep a web starts below the skin, relative to how far the skin is from the bone.
const SUNK: f32 = 0.15;
/// The same for one that fills the space between two limbs.
const SUNK_FOLD: f32 = 0.7;
/// A limb that begins this close to the bottom of a dip, relative to the line, holds the web
/// from there on.
const NEXT: f32 = 0.08;
/// How deep a line dips between two limbs before a web fills it, relative to how far apart
/// its ends are.
const DIP: f32 = 0.25;
/// Pieces that a frill has at least and at most.
const PIECES: [usize; 2] = [4, 7];
/// The most places that a line across to another limb goes through.
const MOST: usize = 6;
/// How far a line may be from the straight way between those, relative to its length.
const OFF: f32 = 0.05;
/// How thick a web is, relative to the limbs around it: a fold of flesh and a wing.
const FLESHY: f32 = 0.4;
const THIN: f32 = 0.12;
/// How hollow the edge of each is.
const FOLD_HOLLOW: f32 = 0.5;
const WING_HOLLOW: f32 = 0.35;
/// The shortest side of a web on another limb, relative to the line.
const SHORT_SIDE: f32 = 0.2;

/// A line on the skin, waiting for its web.
#[derive(Default)]
pub(super) struct Webbing {
    line: Vec<Root>,
    /// The creature without any webs, while the hand is down.
    bare: Option<Field>,
    pull: Option<LinePull>,
}

struct LinePull {
    before: Body,
    /// Which point of the line is in the hand, and where that was.
    at: usize,
    hit: Vec3,
    facing: Vec3,
    /// How much thicker than usual the wheel made it.
    thicker: f32,
    web: Option<Web>,
}

/// What became of a drag with the tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Webbed {
    /// A line is there to pull at.
    Line,
    Web,
    /// Nothing, because the hand did not go far enough.
    TooShort,
    /// The creature's file has no room for it.
    Refused,
}

impl Studio {
    /// Starts a line on the skin. Returns false if there is none under the ray.
    pub fn line_press(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let bare = self.flesh().without_webs(|_| true);
        self.webbing = Webbing {
            line: Vec::new(),
            bare: Some(bare),
            pull: None,
        };
        self.line_draw(camera, at);
        let has_begun = !self.webbing.line.is_empty();
        if !has_begun {
            self.webbing.bare = None;
        }
        has_begun
    }

    /// Whether a line is being drawn, so that all of the way there counts.
    pub fn is_drawing_line(&self) -> bool {
        self.webbing.bare.is_some() && self.webbing.pull.is_none()
    }

    /// Whether a web is being pulled out of the line.
    pub(super) fn is_pulling_web(&self) -> bool {
        self.webbing.pull.is_some()
    }

    pub fn has_line(&self) -> bool {
        !self.webbing.line.is_empty()
    }

    pub fn drop_line(&mut self) {
        self.webbing = Webbing::default();
    }

    /// Where the line is now.
    pub fn web_line(&self) -> Vec<Vec3> {
        let line = self.webbing.line.iter();
        line.filter_map(|spot| spot.posed(self.flesh())).collect()
    }

    fn line_draw(&mut self, camera: &OrbitCamera, at: [f32; 2]) {
        let Some(bare) = &self.webbing.bare else {
            return;
        };
        let Some(hit) = bare.raycast(camera.eye(), camera.ray(at[0], at[1])) else {
            return;
        };
        let step = STEP * bare.bounding_sphere().1;
        let last = self.webbing.line.last().and_then(|last| last.posed(bare));
        if last.is_none_or(|last| last.distance(hit) > step)
            && let Some(spot) = Root::at_rest(bare, bare.at_rest(hit))
        {
            self.webbing.line.push(spot);
        }
    }

    /// Where the line is close to a place in the image, unless the body hides it, and the point
    /// of the line that is nearest to that. Between two limbs it crosses the air.
    pub fn line_near(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<(usize, Vec3)> {
        let [_, _, forward] = camera.axes();
        let away = |p: Vec3| (p - camera.eye()).dot(forward);
        let skin = self.flesh().raycast(camera.eye(), camera.ray(at[0], at[1]));
        let slack = 0.05 * self.flesh().bounding_sphere().1;
        let skin = skin.map_or(f32::INFINITY, away) + slack;
        let line = self.web_line();
        let at = Vec2::from(at);
        let near = (0..line.len()).filter_map(|i| {
            let from = line[i];
            let to = line.get(i + 1).copied().unwrap_or(from);
            let [start, end] = [from, to].map(|p| Vec2::from(camera.locate(p)));
            let along = (at - start).dot(end - start) / (end - start).length_squared();
            let along = if along.is_finite() {
                along.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let place = from.lerp(to, along);
            let far = start.lerp(end, along).distance(at);
            let nearest = i + usize::from(along > 0.5);
            (away(place) < skin && far < reach).then_some((far, (nearest, place)))
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, near)| near)
    }

    /// Takes hold of the line, to pull a web out of it. Returns false if it is not here.
    pub fn line_grab(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        let Some((index, hit)) = self.line_near(camera, at, reach) else {
            return false;
        };
        self.webbing.bare = Some(self.flesh().without_webs(|_| true));
        self.webbing.pull = Some(LinePull {
            before: self.body(),
            at: index,
            hit,
            facing: camera.axes()[2],
            thicker: 1.0,
            web: None,
        });
        true
    }

    /// Brings the line or the web to the pointer.
    pub fn web_line_drag(&mut self, camera: &OrbitCamera, to: [f32; 2]) {
        if self.is_drawing_line() {
            return self.line_draw(camera, to);
        }
        let (Some(bare), Some(pull)) = (&self.webbing.bare, &self.webbing.pull) else {
            return;
        };
        let (eye, ray) = (camera.eye(), camera.ray(to[0], to[1]));
        let ahead = (pull.hit - eye).dot(pull.facing) / ray.dot(pull.facing);
        let by = eye + ray * ahead - pull.hit;
        if ahead <= 0.0 || !by.is_finite() {
            return;
        }
        let line = Line::new(&self.webbing.line, bare);
        let web = line.and_then(|line| {
            let landed = || bare.raycast(eye, ray);
            line.fold(by)
                .or_else(|| line.hang(&self.armature, landed()?))
                .or_else(|| line.wing(&self.armature, landed()?))
                .or_else(|| line.frill(pull.at, by))
        });
        let web = web.map(|mut web| {
            let [thin, thick] = Web::THICKNESS;
            web.thickness = (web.thickness * pull.thicker).clamp(thin, thick);
            web
        });
        self.show_new_web(web);
    }

    /// Makes the web that is being pulled out thicker. Returns false if there is none.
    pub fn web_wheel(&mut self, factor: f32) -> bool {
        let Some(pull) = &mut self.webbing.pull else {
            return false;
        };
        pull.thicker = (pull.thicker * factor).clamp(0.1, 10.0);
        let web = pull.web.clone().map(|mut web| {
            let [thin, thick] = Web::THICKNESS;
            web.thickness = (web.thickness * factor).clamp(thin, thick);
            web
        });
        self.show_new_web(web);
        true
    }

    fn show_new_web(&mut self, web: Option<Web>) {
        self.armature.remove_web(NEW);
        self.armature.remove_web(NEW_TWIN);
        let web = web.map(|mut web| {
            if self.mirror && self.is_in_middle(&web) {
                center(&mut web);
            }
            web
        });
        if let Some(web) = &web {
            let twin = web.twin(&self.armature).filter(|_| self.mirror);
            if let Some(twin) = twin {
                self.armature.add_web(Web {
                    name: NEW_TWIN.into(),
                    ..twin
                });
            }
            self.armature.add_web(web.clone());
        }
        if let Some(pull) = &mut self.webbing.pull {
            pull.web = web;
        }
        self.repose();
    }

    /// Lets go of the line or of the web.
    pub fn web_line_release(&mut self) -> Webbed {
        let bare = self.webbing.bare.take();
        let Some(pull) = self.webbing.pull.take() else {
            let line = bare.as_ref();
            let line = line.and_then(|bare| Line::new(&self.webbing.line, bare));
            let is_long = line
                .zip(bare.as_ref())
                .is_some_and(|(line, bare)| line.length() > SHORTEST * bare.bounding_sphere().1);
            if !is_long {
                self.drop_line();
                return Webbed::TooShort;
            }
            return Webbed::Line;
        };
        let Some(web) = pull.web else {
            return Webbed::TooShort;
        };
        let Some(name) = self.keep_new_web(&web, &pull.before) else {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            self.set_body(pull.before);
            self.repose();
            return Webbed::Refused;
        };
        self.drop_line();
        self.web_in_hand = Some(name);
        self.changes
            .push((self.strokes.len(), Change::Shape(pull.before)));
        self.undone.clear();
        if let Some(document) = &mut self.document {
            document.release();
        }
        self.repose();
        Webbed::Web
    }

    /// Gives the new web a name of its own, in the file too.
    fn keep_new_web(&mut self, web: &Web, before: &Body) -> Option<Arc<str>> {
        let twin = web.twin(&before.armature).filter(|_| self.mirror);
        if let Some(document) = &mut self.document {
            let called = match twin {
                Some(_) => Called::On(side(web, &before.armature)),
                None => Called::Alone,
            };
            let name = document.add_web(web, called)?;
            if let Some(twin) = twin {
                document.also(|document| document.add_web(&twin, Called::TwinOf(&name)))?;
            }
            self.armature = document.build().armature?;
            return Some(name.into());
        }
        self.armature.remove_web(NEW);
        let is_free = |name: &String| self.armature.webs().iter().all(|web| *web.name != **name);
        let name: Arc<str> = (1..).map(|i| format!("skin{i}")).find(is_free)?.into();
        self.armature.add_web(Web {
            name: name.clone(),
            ..web.clone()
        });
        Some(name)
    }
}

/// The side of the body that a web is on.
fn side(web: &Web, body: &Armature) -> Side {
    let mut spots = web.sides.iter().flatten();
    let named = spots.find_map(|spot| Side::of(&spot.home));
    named.unwrap_or_else(|| {
        let flesh = body.compile().ok();
        let edge = web.sides[1].iter().chain(&web.sides[0]);
        let aside = edge.filter_map(|spot| Some(spot.place(flesh.as_ref()?)?.x - body.middle()));
        Side::at(aside.sum())
    })
}

/// The limb that a bone is a part of.
fn limb(bone: &str) -> &str {
    bone.split('.').next().unwrap_or_default()
}

/// A line on a body in a pose.
struct Line<'a> {
    flesh: &'a Field,
    spots: Vec<(&'a Root, Vec3)>,
    /// How far along it each spot is, in meters.
    along: Vec<f32>,
}

impl<'a> Line<'a> {
    fn new(line: &'a [Root], flesh: &'a Field) -> Option<Self> {
        let spots = line.iter();
        let spots: Vec<_> = spots
            .filter_map(|spot| Some((spot, spot.posed(flesh)?)))
            .collect();
        let mut far = 0.0;
        let mut along = vec![0.0];
        along.extend(spots.windows(2).map(|ends| {
            far += ends[0].1.distance(ends[1].1);
            far
        }));
        (spots.len() > 1).then_some(Self {
            flesh,
            spots,
            along,
        })
    }

    fn length(&self) -> f32 {
        self.along[self.spots.len() - 1]
    }

    /// How thick the limbs under it are.
    fn thick(&self) -> f32 {
        let radii = self.spots.iter().filter_map(|(spot, _)| {
            let [a, b] = self.flesh.part(&spot.home)?.posed.radii();
            Some(a + (b - a) * spot.along)
        });
        let radii: Vec<_> = radii.collect();
        radii.iter().sum::<f32>() / radii.len().max(1) as f32
    }

    /// The spot this far along it, in meters.
    fn nearest(&self, along: f32) -> usize {
        let spots = 0..self.spots.len();
        let off = |i: &usize| (self.along[*i] - along).abs();
        spots.min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0)
    }

    /// The same spots, that deep below the skin.
    fn sunk(&self, spots: &[usize], deep: f32) -> Vec<Root> {
        let left = Vec3::new(1.0 - deep, 1.0, 1.0 - deep);
        let spots = spots.iter().map(|i| {
            let spot = self.spots[*i].0;
            Root {
                offset: spot.offset * left,
                ..spot.clone()
            }
        });
        spots.collect()
    }

    /// The fewest spots from one to another that still follow it. They come in that order,
    /// which can be backward.
    fn sketch(&self, from: usize, to: usize) -> Vec<usize> {
        let mut kept = vec![from.min(to), from.max(to)];
        let is_bend = |kept: &[usize]| {
            let gaps = kept.windows(2).flat_map(|ends| {
                let [a, b] = [self.spots[ends[0]].1, self.spots[ends[1]].1];
                (ends[0] + 1..ends[1]).map(move |i| {
                    let way = b - a;
                    let p = self.spots[i].1;
                    let t = (p - a).dot(way) / way.length_squared().max(1e-12);
                    (i, p.distance(a + way * t.clamp(0.0, 1.0)))
                })
            });
            gaps.max_by(|a, b| a.1.total_cmp(&b.1))
        };
        while kept.len() < MOST
            && let Some((bend, off)) = is_bend(&kept)
            && off > OFF * self.length()
        {
            kept.push(bend);
            kept.sort_unstable();
        }
        if from > to {
            kept.reverse();
        }
        kept
    }

    /// A web that fills the dip of the line between two limbs. `None` if it has none.
    fn fold(&self, by: Vec3) -> Option<Web> {
        let last = self.spots.len() - 1;
        let [(first, a), (end, b)] = [self.spots[0], self.spots[last]];
        if limb(&first.home) == limb(&end.home) {
            return None;
        }
        let chord = b - a;
        let off = |p: Vec3| {
            let t = (p - a).dot(chord) / chord.length_squared().max(1e-12);
            a + chord * t.clamp(0.0, 1.0) - p
        };
        let deep = |i: &usize| off(self.spots[*i].1).length();
        let bottom = (1..last).max_by(|a, b| deep(a).total_cmp(&deep(b)))?;
        let mouth = off(self.spots[bottom].1);
        if mouth.length() < DIP * chord.length() {
            return None;
        }
        let out = by.dot(mouth) / mouth.length_squared();
        if out < 0.05 {
            return None;
        }
        // It comes out to the ends of the line, and gets tighter from there.
        let reach = out.min(1.0);
        let tight = (out - 1.0).clamp(0.0, 1.0);
        let side = |to: usize| {
            let far = self.along[bottom] + (self.along[to] - self.along[bottom]) * reach;
            let mut end = self.nearest(far);
            if end == bottom {
                end = if to > bottom { bottom + 1 } else { bottom - 1 };
            }
            // From where that limb begins, so that each side goes with its own.
            let own = limb(&self.spots[to].0.home);
            let is_own = |i: &usize| limb(&self.spots[*i].0.home) == own;
            let start = match to > bottom {
                true => (bottom..=end).find(is_own),
                false => (end..=bottom).rev().find(is_own),
            };
            let start = start.filter(|start| *start != end).unwrap_or(bottom);
            let mut side = self.sketch(start, end);
            if (self.along[start] - self.along[bottom]).abs() > NEXT * self.length() {
                side.insert(0, bottom);
            }
            self.sunk(&side, SUNK_FOLD)
        };
        Some(Web {
            name: NEW.into(),
            sides: [side(0), side(last)],
            thickness: FLESHY * self.thick(),
            hollow: FOLD_HOLLOW * (1.0 - tight),
            hangs: false,
        })
    }

    /// A web that hangs from the limb under the line, over at least one of its joints, and
    /// ends at another limb or the body. The line can begin further out, on a finger, and
    /// then the free edge starts there. `None` if the line is on anything else.
    fn hang(&self, body: &Armature, landed: Vec3) -> Option<Web> {
        let there = Root::at_rest(self.flesh, self.flesh.at_rest(landed))?;
        if self
            .spots
            .iter()
            .any(|(own, _)| limb(&own.home) == limb(&there.home))
        {
            return None;
        }
        let [a, b] = [self.spots[0].0, self.spots[self.spots.len() - 1].0];
        let from = |spot: &Root| body.find(&spot.home);
        let is_above = |upper: &Root, lower: &Root| {
            let mut line = std::iter::successors(from(lower), |joint| body.parent_of(*joint));
            line.any(|joint| Some(joint) == from(upper))
        };
        let (inner, outer) = match (is_above(a, b), is_above(b, a)) {
            (true, false) => (a, b),
            (false, true) => (b, a),
            _ => return None,
        };
        let arm = limb(&inner.home);
        // What grows on the line itself does not hold its other end.
        let mut below = std::iter::successors(from(&there), |joint| body.parent_of(*joint));
        if below.any(|joint| limb(body.name(joint)) == arm) {
            return None;
        }
        // Where the arm ends, if the line goes on from there.
        let way = std::iter::successors(from(outer), |joint| body.parent_of(*joint));
        let wrist = way
            .map(|joint| body.name(joint))
            .find(|name| limb(name) == arm)?;
        let wrist = match limb(&outer.home) == arm {
            true => Root::on(outer.home.clone(), outer.along),
            false => Root::on(wrist, 1.0),
        };
        // All of what the line passed has to be there.
        let is_known = |spot: &Root| [arm, limb(&outer.home)].contains(&limb(&spot.home));
        if wrist.home == inner.home || !self.spots.iter().all(|(spot, _)| is_known(spot)) {
            return None;
        }
        let on = |spot: &Root| Root::on(spot.home.clone(), spot.along);
        let web = Web {
            name: NEW.into(),
            sides: [vec![wrist, on(inner)], vec![on(outer), on(&there)]],
            thickness: THIN * self.thick(),
            hollow: WING_HOLLOW,
            hangs: true,
        };
        let mut trial = body.clone();
        trial.remove_web(NEW);
        trial.remove_web(NEW_TWIN);
        trial.add_web(web.clone());
        let laid = trial.compile().ok()?;
        laid.webs()
            .iter()
            .any(|panel| *panel.web == *NEW)
            .then_some(web)
    }

    /// A web to the limb at `landed`. `None` if the line is on that one.
    fn wing(&self, body: &Armature, landed: Vec3) -> Option<Web> {
        let spot = Root::at_rest(self.flesh, self.flesh.at_rest(landed))?;
        let there = limb(&spot.home);
        if self.spots.iter().any(|(own, _)| limb(&own.home) == there) {
            return None;
        }
        // Its bones in a row, from the body outward.
        let bones: Vec<_> = body.joints(&Default::default());
        let bones = bones.iter().map(|(joint, _)| body.name(*joint));
        let bones = bones.filter(|name| limb(name) == there);
        let bones =
            bones.filter(|name| !name.ends_with(".0") || there == limb(body.name(Armature::ROOT)));
        let mut far = 0.0;
        let bones = bones.filter_map(|name| {
            let bone = &self.flesh.part(name)?.posed;
            let from = far;
            far += bone.length();
            Some((name, from, bone))
        });
        let bones: Vec<_> = bones.filter(|(.., bone)| bone.length() > 1e-6).collect();
        let nearest = |p: Vec3| {
            let on = bones.iter().map(|(_, from, bone)| {
                let way = bone.end() - bone.start();
                let t = (p - bone.start()).dot(way) / way.length_squared();
                let t = t.clamp(0.0, 1.0);
                (from + bone.length() * t, p.distance(bone.start() + way * t))
            });
            on.min_by(|a, b| a.1.total_cmp(&b.1))
        };
        let place = |far: f32| {
            let mut bones = bones.iter().rev();
            let (name, from, bone) = bones.find(|(_, from, _)| *from <= far)?;
            Some(Root::on(
                *name,
                ((far - from) / bone.length()).clamp(0.0, 1.0),
            ))
        };
        // It starts at the end of the line that is closer, where the two limbs meet.
        let last = self.spots.len() - 1;
        let [a, b] = [nearest(self.spots[0].1)?, nearest(self.spots[last].1)?];
        let ([start, end], ends) = match a.1 <= b.1 {
            true => ([a, b], [0, last]),
            false => ([b, a], [last, 0]),
        };
        // As far out as the hand went, or as the line goes if that is further.
        let hand = nearest(landed)?.0;
        let is_hand = (hand - start.0).abs() > (end.0 - start.0).abs();
        let mut to = if is_hand { hand } else { end.0 };
        let least = SHORT_SIDE * self.length();
        if (to - start.0).abs() < least {
            let is_back = to < start.0 || start.0 + least > far;
            to = start.0 + if is_back { -least } else { least };
        }
        let to = to.clamp(0.0, far);
        let other = vec![place(start.0)?, place(to)?];
        if other[0] == other[1] {
            return None;
        }
        Some(Web {
            name: NEW.into(),
            sides: [self.sunk(&self.sketch(ends[0], ends[1]), SUNK), other],
            thickness: THIN * self.thick(),
            hollow: WING_HOLLOW,
            hangs: false,
        })
    }

    /// Skin with a free edge that goes through the hand.
    fn frill(&self, at: usize, by: Vec3) -> Option<Web> {
        if by.length() < 0.05 * self.thick() {
            return None;
        }
        let bones = self.spots.windows(2);
        let bones = bones
            .filter(|ends| ends[0].0.home != ends[1].0.home)
            .count();
        let pieces = (PIECES[0] + bones).min(PIECES[1]).min(self.spots.len() - 1);
        let step = self.length() / pieces as f32;
        let mut feet: Vec<_> = (0..=pieces)
            .map(|i| self.nearest(step * i as f32))
            .collect();
        feet.dedup();
        // The way out of the bone. The edge turns along with that, so that it flares around
        // a neck.
        let out = |i: usize| {
            let (spot, _) = self.spots[i];
            let across = Vec3::new(spot.offset.x, 0.0, spot.offset.z);
            let [_, seat] = spot.seats(self.flesh)?;
            (seat.turn * across).try_normalize().map(|out| (out, seat))
        };
        let high = |i: usize| {
            let t = self.along[i] / self.length();
            1.0 - (2.0 * t - 1.0).abs().powf(2.5)
        };
        let held = out(at).map(|(out, _)| out);
        let tallest = high(at).max(0.4);
        let foot = self.sunk(&feet, SUNK);
        let edge = feet.iter().zip(&foot).map(|(i, foot)| {
            let [_, seat] = foot.seats(self.flesh)?;
            let turn = match (held, out(*i)) {
                (Some(held), Some((out, _))) if held.dot(out) > -0.95 => {
                    Quat::from_rotation_arc(held, out)
                }
                _ => Quat::IDENTITY,
            };
            let to = self.spots[*i].1 + turn * by * (high(*i) / tallest);
            let share = high(*i);
            let offset = if share < 1e-3 {
                foot.offset
            } else {
                seat.inside(to)
            };
            Some(Root {
                offset,
                ..foot.clone()
            })
        });
        let edge = edge.collect::<Option<Vec<_>>>()?;
        (feet.len() > 1).then(|| Web {
            name: NEW.into(),
            sides: [foot, edge],
            thickness: THIN * self.thick(),
            hollow: 0.0,
            hangs: false,
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use flesh_creature::Document;
    use flesh_kernel::Pose;

    use super::*;

    const BEAST: &str = "creature beast { anatomy {
        bone spine {
            points = [(0, 0, 0), (0, 0.5, 0), (0, 1, 0)]
            radius = [0.12, 0.14, 0.1]
        }
        bone arm_left {
            parent = spine.points[1.8]
            points = [(0.1, 0, 0), (0.45, -0.05, 0), (0.8, -0.1, 0)]
            radius = [0.05, 0.045, 0.03]
        }
        bone arm_right {
            parent = spine.points[1.8]
            points = [(-0.1, 0, 0), (-0.45, -0.05, 0), (-0.8, -0.1, 0)]
            radius = [0.05, 0.045, 0.03]
        }
    } }";

    fn open(name: &str, text: &str) -> Studio {
        let path = std::env::temp_dir().join(format!("flesh-webbing-{name}.flesh"));
        std::fs::write(&path, text).unwrap();
        Studio::open(Document::open(&path).unwrap()).unwrap()
    }

    fn facing(studio: &Studio, yaw: f32, pitch: f32) -> OrbitCamera {
        OrbitCamera {
            yaw,
            pitch,
            ..OrbitCamera::framing(studio.flesh().bounding_sphere())
        }
    }

    /// Goes from place to place in the image, in small steps.
    fn along(places: &[[f32; 2]]) -> Vec<[f32; 2]> {
        let steps = places.windows(2).flat_map(|ends| {
            (1..=20).map(move |i| {
                let t = i as f32 / 20.0;
                [0, 1].map(|k| ends[0][k] + (ends[1][k] - ends[0][k]) * t)
            })
        });
        std::iter::once(places[0]).chain(steps).collect()
    }

    /// Draws a line through these places on the body, and pulls it from one place to another.
    fn web(studio: &mut Studio, camera: &OrbitCamera, line: &[Vec3], ends: [Vec3; 2]) -> Webbed {
        draw(studio, camera, line);
        pull(studio, camera, ends)
    }

    fn draw(studio: &mut Studio, camera: &OrbitCamera, line: &[Vec3]) {
        let line: Vec<_> = line.iter().map(|p| camera.locate(*p)).collect();
        assert!(studio.line_press(camera, line[0]));
        for at in along(&line) {
            studio.web_line_drag(camera, at);
        }
        assert_eq!(studio.web_line_release(), Webbed::Line);
    }

    fn pull(studio: &mut Studio, camera: &OrbitCamera, ends: [Vec3; 2]) -> Webbed {
        let ends = ends.map(|p| camera.locate(p));
        assert!(studio.line_grab(camera, ends[0], 0.02));
        for at in along(&ends).into_iter().step_by(5) {
            studio.web_line_drag(camera, at);
        }
        studio.web_line_release()
    }

    /// How far the skin in a box is from what it would be if the creature came out of its file.
    pub(crate) fn leftover_clay(studio: &Studio, [low, high]: [Vec3; 2]) -> f32 {
        let rest = studio.resting_shape();
        let mut anew = flesh_kernel::Clay::new(rest.clone());
        anew.follow(&rest, &studio.strokes);
        let [mut a, mut b] = [rest.clone(), rest];
        a.set_clay(Some(studio.clay.clone()));
        b.set_clay(Some(std::sync::Arc::new(anew)));
        let away = |i: usize| {
            let at = Vec3::new(0.618_034, 0.754_878, 0.569_84) * i as f32;
            let p = low + (high - low) * at.fract();
            (a.distance(p).value - b.distance(p).value).abs()
        };
        (0..4_000).map(away).fold(0.0, f32::max)
    }

    #[test]
    fn sculpting_goes_along_with_a_new_web() {
        let mut studio = open("clay", BEAST);
        studio.set_mirror(false);
        let camera = facing(&studio, 0.0, 0.0);
        let ray = |x: f32, y: f32| {
            let [x, y] = camera.locate(Vec3::new(x, y, 0.0));
            camera.ray(x, y)
        };
        assert!(studio.sculpt_press(&camera, ray(0.3, 0.86), false, false));
        for i in 1..=20 {
            studio.sculpt_drag(camera.eye(), ray(0.3 + 0.015 * i as f32, 0.86));
        }
        studio.sculpt_release();
        studio.finish_clay();
        let line = [Vec3::new(0.25, 0.86, 0.0), Vec3::new(0.7, 0.81, 0.0)];
        let ends = [Vec3::new(0.45, 0.85, 0.0), Vec3::new(0.45, 0.45, 0.0)];
        assert_eq!(web(&mut studio, &camera, &line, ends), Webbed::Web);
        studio.finish_clay();

        let most = leftover_clay(
            &studio,
            [Vec3::new(0.2, 0.4, -0.1), Vec3::new(0.8, 1.0, 0.1)],
        );
        assert!(most < 1e-3, "{most}");
    }

    fn is_solid(studio: &Studio, x: f32, y: f32) -> bool {
        let from = Vec3::new(x, y, 5.0);
        studio.flesh.raycast(from, -Vec3::Z).is_some()
    }

    /// The file has to say what is on the screen, and undo has to be exact.
    fn check(mut studio: Studio, before: &Option<[String; 2]>) {
        studio.save().unwrap();
        let after = studio.contents();
        let path = studio.document.as_ref().unwrap().path().to_owned();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.webs(), studio.armature.webs());
        if let Some(folder) = std::env::var_os("FLESH_KEEP") {
            let name = path.file_name().unwrap();
            std::fs::copy(&path, std::path::Path::new(&folder).join(name)).unwrap();
        }
        while studio.can_undo() {
            studio.undo();
        }
        assert_eq!(studio.contents(), *before);
        while studio.can_redo() {
            studio.redo();
        }
        assert_eq!(studio.contents(), after);
    }

    #[test]
    fn a_line_down_the_body_becomes_a_wing_to_the_arm() {
        let mut studio = open("wing", BEAST);
        studio.set_mirror(true);
        let before = studio.contents();
        let camera = facing(&studio, 0.0, 0.0);
        let flank = [Vec3::new(0.09, 0.8, 0.0), Vec3::new(0.11, 0.1, 0.0)];
        let hand = Vec3::new(0.7, 0.81, 0.0);
        assert!(!is_solid(&studio, 0.3, 0.6));
        let done = web(
            &mut studio,
            &camera,
            &flank,
            [Vec3::new(0.12, 0.45, 0.0), hand],
        );
        assert_eq!(done, Webbed::Web);
        assert_eq!(studio.armature.webs().len(), 2);
        for side in [1.0, -1.0] {
            assert!(is_solid(&studio, side * 0.3, 0.6));
            assert!(is_solid(&studio, side * 0.5, 0.75));
            assert!(!is_solid(&studio, side * 0.6, 0.2));
        }
        // It stays on the arm when that goes down.
        let shoulder = studio.armature.find("arm_left.0").unwrap();
        let mut pose = Pose::default();
        pose.bend(shoulder, Quat::from_rotation_z(-0.6));
        let posed = studio.armature.compile_posed(&pose).unwrap();
        let there = posed.raycast(Vec3::new(0.25, 0.55, 5.0), -Vec3::Z);
        assert!(there.is_some());
        // Its reach can be changed later.
        assert!(studio.set_web_dial(0, 0.5));
        studio.web_release();
        assert!((studio.web_dials()[0].value - 0.5).abs() < 0.03);
        check(studio, &before);
    }

    #[test]
    fn a_line_along_the_arm_becomes_a_wing_that_hangs_from_it() {
        let finger = "bone finger_left {
            parent = arm_left.points[2]
            points = [(0.02, -0.02, 0), (0.2, -0.3, 0), (0.35, -0.6, 0)]
            radius = [0.02, 0.016, 0.012]
        }
        bone finger_right {
            parent = arm_right.points[2]
            points = [(-0.02, -0.02, 0), (-0.2, -0.3, 0), (-0.35, -0.6, 0)]
            radius = [0.02, 0.016, 0.012]
        }
    } }";
        let hand = format!("{}{finger}", BEAST.trim_end_matches([' ', '}']));
        for (name, text, tip) in [
            ("bare-arm", BEAST, Vec3::new(0.78, 0.8, 0.0)),
            ("hand", &hand, Vec3::new(1.12, 0.25, 0.0)),
        ] {
            let mut studio = open(name, text);
            studio.set_mirror(true);
            let before = studio.contents();
            let camera = facing(&studio, 0.0, 0.0);
            let elbow = Vec3::new(0.45, 0.85, 0.0);
            let wrist = Vec3::new(0.8, 0.8, 0.0);
            let shoulder = Vec3::new(0.2, 0.885, 0.0);
            let line = match name {
                "hand" => vec![tip, Vec3::new(1.0, 0.48, 0.0), wrist, elbow, shoulder],
                _ => vec![tip, elbow, shoulder],
            };
            let done = web(
                &mut studio,
                &camera,
                &line,
                [elbow, Vec3::new(0.0, 0.1, 0.0)],
            );
            assert_eq!(done, Webbed::Web);
            assert_eq!(studio.armature.webs().len(), 2, "{name}");
            assert!(studio.armature.webs().iter().all(|web| web.hangs));
            for side in [1.0, -1.0] {
                assert!(is_solid(&studio, side * 0.3, 0.6), "{name}");
                assert!(!is_solid(&studio, side * 0.7, 0.1), "{name}");
            }
            // It stays behind the elbow when that bends.
            let mut pose = Pose::default();
            let bent = studio.armature.find("arm_left.1").unwrap();
            pose.bend(bent, Quat::from_rotation_z(1.2));
            let posed = studio.armature.compile_posed(&pose).unwrap();
            let is_there = |x, y| posed.raycast(Vec3::new(x, y, 5.0), -Vec3::Z).is_some();
            assert!(!is_there(0.35, 1.0), "{name} crosses the arm");
            assert!(is_there(0.3, 0.7), "{name}");
            let reach = studio.web_dials()[0].value;
            assert!(studio.set_web_dial(0, 0.6 * reach));
            studio.web_release();
            let now = studio.web_dials()[0].value;
            assert!((now - 0.6 * reach).abs() < 0.03, "{name}: {now} of {reach}");
            assert!(studio.web_marks().iter().all(|line| line.len() > 10));
            check(studio, &before);
        }
    }

    #[test]
    fn a_line_that_is_let_go_in_the_open_becomes_a_frill() {
        let mut studio = open("frill", BEAST);
        studio.set_mirror(true);
        let before = studio.contents();
        let camera = facing(&studio, 0.0, 0.0);
        // Along the top of an arm, over the elbow.
        let line = [Vec3::new(0.25, 0.9, 0.0), Vec3::new(0.7, 0.83, 0.0)];
        let [from, to] = [Vec3::new(0.48, 0.87, 0.0), Vec3::new(0.52, 1.15, 0.0)];
        assert_eq!(web(&mut studio, &camera, &line, [from, to]), Webbed::Web);
        assert!(studio.armature.webs().iter().all(Web::is_free));
        for side in [1.0, -1.0] {
            assert!(is_solid(&studio, side * 0.5, 1.1), "{side}");
            assert!(!is_solid(&studio, side * 0.5, 1.25));
        }
        let tall = studio.web_dials()[0].value;
        assert!(studio.set_web_dial(0, 0.5 * tall));
        studio.web_release();
        assert!(!is_solid(&studio, 0.5, 1.1) && is_solid(&studio, 0.5, 0.98));
        // As low as it gets, and up again after that was let go.
        let offsets = |studio: &Studio| -> Vec<Vec3> {
            let webs = studio.armature.webs().iter();
            webs.flat_map(|web| web.sides[1].iter().map(|spot| spot.offset))
                .collect()
        };
        let old = offsets(&studio);
        for high in [0.0, 0.5 * tall] {
            assert!(studio.set_web_dial(0, high));
            studio.web_release();
        }
        for (old, new) in old.iter().zip(offsets(&studio)) {
            assert!(old.distance(new) < 0.02 * tall, "{old} {new}");
        }
        // Its edge comes along with the hand, there and not at its ends.
        let grip = camera.locate(Vec3::new(0.5, 0.98, 0.0));
        assert!(studio.web_press(&camera, camera.ray(grip[0], grip[1])));
        let to = camera.locate(Vec3::new(0.5, 1.2, 0.0));
        studio.web_drag(camera.eye(), camera.ray(to[0], to[1]));
        studio.web_release();
        for side in [1.0, -1.0] {
            assert!(is_solid(&studio, side * 0.5, 1.15), "{side}");
            assert!(!is_solid(&studio, side * 0.25, 1.15));
        }
        check(studio, &before);
    }

    #[test]
    fn a_crest_down_the_middle_stays_in_the_middle() {
        let mut studio = open("crest", BEAST);
        studio.set_mirror(true);
        let before = studio.contents();
        // Drawn from behind, not quite straight, and pulled from the side.
        let behind = facing(&studio, std::f32::consts::PI, 0.0);
        let line = [Vec3::new(0.004, 0.95, 0.0), Vec3::new(-0.004, 0.1, 0.0)];
        draw(&mut studio, &behind, &line);
        let camera = facing(&studio, std::f32::consts::FRAC_PI_2, 0.0);
        let ends = [Vec3::new(0.0, 0.5, -0.14), Vec3::new(0.0, 0.55, -0.4)];
        assert_eq!(pull(&mut studio, &camera, ends), Webbed::Web);
        assert_eq!(studio.armature.webs().len(), 1);
        let on = |x: f32| studio.flesh.distance(Vec3::new(x, 0.5, -0.3)).value;
        assert!(on(0.0) < 0.0 && (on(0.05) - on(-0.05)).abs() < 1e-3);
        check(studio, &before);
    }

    #[test]
    fn a_line_down_one_finger_and_up_the_next_fills_in_between() {
        let hand = "creature hand { anatomy {
            bone palm { 
                points = [(0, 0, 0), (0, 0.1, 0)]
                radius = 0.04
            }
            bone thumb {
                parent = palm.points[1]
                points = [(0, 0, 0), (-0.08, 0.08, 0), (-0.16, 0.16, 0)]
                radius = 0.02
            }
            bone finger {
                parent = palm.points[1]
                points = [(0, 0, 0), (0.06, 0.1, 0), (0.12, 0.2, 0)]
                radius = 0.02
            }
        } }";
        let mut studio = open("fold", hand);
        let before = studio.contents();
        let camera = facing(&studio, 0.0, 0.0);
        let line = [
            Vec3::new(-0.13, 0.24, 0.0),
            Vec3::new(-0.02, 0.135, 0.0),
            Vec3::new(0.09, 0.27, 0.0),
        ];
        let done = web(
            &mut studio,
            &camera,
            &line,
            [line[1], Vec3::new(-0.02, 0.27, 0.0)],
        );
        assert_eq!(done, Webbed::Web);
        let [fold] = studio.armature.webs() else {
            panic!("there should be one");
        };
        // Meaty where it starts.
        assert!(fold.thickness > 0.005 && !fold.is_free());
        assert!(is_solid(&studio, -0.02, 0.17));
        assert!(!is_solid(&studio, -0.02, 0.26));
        // It folds up and does not come off when the thumb closes.
        let thumb = studio.armature.find("thumb.0").unwrap();
        for shut in [0.3, 0.6] {
            let mut pose = Pose::default();
            pose.bend(thumb, Quat::from_rotation_z(-shut));
            let flesh = studio.armature.compile_posed(&pose).unwrap();
            let ends = ["thumb.1", "finger.1"].map(|name| flesh.part(name).unwrap().posed.end());
            let middle = ends[0]
                .lerp(ends[1], 0.5)
                .lerp(Vec3::new(0.0, 0.1, 0.0), 0.35);
            let there = flesh.raycast(middle + 5.0 * Vec3::Z, -Vec3::Z);
            assert!(there.is_some(), "{shut}");
        }
        check(studio, &before);
    }

    #[test]
    fn the_sample_arm_gets_a_fold_between_thumb_and_finger() {
        let text = include_str!("../../samples/arm.flesh");
        let mut studio = open("arm", text);
        let before = studio.contents();
        let webs = studio.armature.webs().len();
        let at = |studio: &Studio, name: &str| {
            let joint = studio.armature.find(name).unwrap();
            let joints = studio.armature.joints(&studio.pose);
            joints.into_iter().find(|(j, _)| *j == joint).unwrap().1
        };
        let [thumb, finger] = ["thumb.2", "index.1"].map(|name| at(&studio, name));
        let valley = at(&studio, "thumb.1").lerp(at(&studio, "palm_index.1"), 0.5);
        let valley = valley.lerp(at(&studio, "hand.0"), 0.45);
        // Straight at the gap between the two.
        let out = (thumb - valley).cross(finger - valley).normalize();
        let camera = (0..64)
            .flat_map(|i| (-12..=12).map(move |k| (0.1 * i as f32, 0.1 * k as f32)))
            .map(|(yaw, pitch)| facing(&studio, yaw, pitch))
            .max_by(|a, b| a.axes()[2].dot(out).total_cmp(&b.axes()[2].dot(out)))
            .unwrap();
        println!(
            "yaw {} pitch {}",
            camera.yaw.to_degrees(),
            camera.pitch.to_degrees()
        );
        let done = web(
            &mut studio,
            &camera,
            &[thumb, valley, finger],
            [valley, thumb.lerp(finger, 0.5)],
        );
        assert_eq!(done, Webbed::Web);
        assert_eq!(studio.armature.webs().len(), webs + 1);
        check(studio, &before);

        // It still fills the gap when the thumb closes, and gets smaller.
        let path = std::env::temp_dir().join("flesh-webbing-arm.flesh");
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let edge = |studio: &Studio| {
            let webs = studio.flesh.webs().iter();
            let panel = &webs.last().unwrap().panel;
            [0.0, 0.5, 1.0].map(|u| panel.point(u, 1.0))
        };
        let open = edge(&studio);
        let base = studio.armature.find("thumb.0").unwrap();
        let knuckle = at(&studio, "thumb.0");
        let axis = (thumb - knuckle).cross(finger - knuckle).normalize();
        studio.pose.bend(base, Quat::from_axis_angle(axis, 0.4));
        studio.rebuild();
        let shut = edge(&studio);
        let wide = |edge: [Vec3; 3]| edge[0].distance(edge[2]);
        assert!(
            wide(shut) < 0.8 * wide(open),
            "{open} {shut}",
            open = wide(open),
            shut = wide(shut)
        );
        assert!(studio.flesh.distance(shut[1]).value < 0.003);
        crate::studio::beating::keep(&mut studio, "arm-closed");
    }

    #[test]
    fn clicks_and_short_pulls_leave_nothing() {
        let mut studio = open("nothing", BEAST);
        let before = studio.contents();
        let camera = facing(&studio, 0.0, 0.0);
        assert!(!studio.line_press(&camera, [0.49, 0.49]));
        let at = camera.locate(Vec3::new(0.0, 0.5, 0.0));
        assert!(studio.line_press(&camera, at));
        assert_eq!(studio.web_line_release(), Webbed::TooShort);
        assert!(!studio.has_line());
        let line = [Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.0, 0.7, 0.0)];
        let done = web(&mut studio, &camera, &line, [line[0], line[0]]);
        assert_eq!(done, Webbed::TooShort);
        assert!(studio.has_line());
        assert!(!studio.can_undo());
        assert_eq!(studio.contents(), before);
    }

    #[test]
    fn a_line_can_be_grabbed_where_it_crosses_the_air() {
        let mut studio = open("air", BEAST);
        let camera = facing(&studio, 0.0, 0.0);
        // From an arm to the spine below it, with air between them.
        draw(
            &mut studio,
            &camera,
            &[Vec3::new(0.6, 0.83, 0.0), Vec3::new(0.0, 0.2, 0.0)],
        );
        let line = studio.web_line();
        let gap = line.windows(2).max_by(|a, b| {
            let long = |pair: &&[Vec3]| pair[0].distance(pair[1]);
            long(a).total_cmp(&long(b))
        });
        let middle = gap.map(|pair| pair[0].midpoint(pair[1])).unwrap();
        let at = camera.locate(middle);
        assert!(
            studio
                .flesh()
                .raycast(camera.eye(), camera.ray(at[0], at[1]))
                .is_none()
        );
        assert!(studio.line_near(&camera, at, 0.01).is_some());
        assert!(studio.line_grab(&camera, at, 0.01));
    }
}
