//! Putting ready-made pieces on the body, and making pieces of what is there.

use std::collections::HashSet;

use flesh_kernel::{Armature, Pose, Side, Vec3, twin_name};

use super::{Called, Document, webs};
use crate::body::{is_limb, parent_place, place, properties};
use crate::graft::{self, Fit, Names, Piece, arc};
use crate::pieces::{self, What};
use crate::value::Value;

/// Where a piece goes.
#[derive(Clone, Copy, Debug)]
pub struct Graft<'a> {
    /// The joint that it grows from, and the next one with how far toward that, if it is on
    /// the side of a bone.
    pub from: &'a str,
    pub toward: Option<(&'a str, f32)>,
    /// Where the piece starts, at rest.
    pub at: Vec3,
    pub fit: Fit,
    /// If it gets a twin, the side that it is on itself.
    pub side: Option<Side>,
}

/// The limbs of a piece that are on the body itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grafted {
    pub limbs: Vec<String>,
}

/// What a part is called without its number and its side.
pub(super) fn stem(name: &str) -> &str {
    let side = Side::of(name).map_or("", Side::ending);
    let name = name.strip_suffix(side).unwrap_or(name);
    match name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_') {
        "" => "part",
        stem => stem,
    }
}

pub(super) fn limbs(body: &Armature) -> Vec<String> {
    let joints = body.joints(&Pose::default());
    let names = joints.iter().map(|(joint, _)| body.name(*joint));
    let first = names.filter_map(|name| name.strip_suffix(".0"));
    first.map(str::to_owned).collect()
}

fn has(body: &Armature, limb: &str) -> bool {
    body.find(&format!("{limb}.0")).is_some()
}

/// The limb that a limb grows from.
pub(super) fn host_of(body: &Armature, limb: &str) -> Option<String> {
    let host = body.parent_of(body.find(&format!("{limb}.0"))?)?;
    Some(place(body.name(host))?.0.to_owned())
}

/// The limbs that go with this one, such as the other fingers of a hand: they grow from the
/// same limb, are called the same but for a number, and have as many joints.
pub fn alike(body: &Armature, limb: &str) -> Vec<String> {
    let Some(host) = host_of(body, limb) else {
        return Vec::new();
    };
    let count = |limb: &str| {
        let joints = (0..).map(|i| body.find(&format!("{limb}.{i}")));
        joints.take_while(Option::is_some).count()
    };
    let others = limbs(body).into_iter().filter(|other| {
        other != limb
            && stem(other) == stem(limb)
            && host_of(body, other).as_ref() == Some(&host)
            && count(other) == count(limb)
    });
    others.collect()
}

/// A place on a limb: where it is at rest, which way the limb goes there, and how thick it
/// is.
pub(super) fn spot(body: &Armature, limb: &str, at: f64) -> Option<(Vec3, Vec3, f32)> {
    let point = |i: f64| Some(body.joint_at_rest(body.find(&format!("{limb}.{i}"))?));
    let (here, t) = (at.floor(), at.fract() as f32);
    let a = point(here)?;
    let next = point(here + 1.0);
    let (at, radius) = match &next {
        Some(b) => (
            a.position.lerp(b.position, t),
            a.radius + (b.radius - a.radius) * t,
        ),
        None => (a.position, a.radius),
    };
    let way = match next {
        Some(b) => b.position - a.position,
        None => a.position - point(here - 1.0)?.position,
    };
    Some((at, way.try_normalize()?, radius))
}

impl Document {
    /// Puts a copy of a piece on the body, with its twin if it gets one. Call this for every
    /// move of the pointer, and finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel). Returns `None`, and leaves the creature as it was, if this
    /// file cannot have it there.
    pub fn graft(&mut self, piece: &Piece, to: &Graft<'_>) -> Option<Grafted> {
        self.cancel();
        let drag = self.start("");
        let grafted = self.try_graft(piece, to);
        if grafted.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        grafted
    }

    fn try_graft(&mut self, piece: &Piece, to: &Graft<'_>) -> Option<Grafted> {
        let (parent, host, seat) = self.socket(to.from, to.toward)?;
        let material = self.material(host);
        let names = self.graft_names(piece.blocks.iter().map(|block| &*block.name), to.side)?;
        let mut limbs = Vec::new();
        for block in &piece.blocks {
            let name = &names[&block.name];
            let (mut lines, points) = block.lines(&names, to.fit);
            if block.hangs.is_some() {
                let points = points.iter().map(|p| to.at + *p);
                lines.insert(0, ("parent", parent.clone()));
                lines.insert(1, ("points", webs::offsets(points, seat)));
                limbs.push(name.clone());
            }
            if is_limb(&block.kind) && !block.has("front") {
                // What is straight ahead for the piece may not be that here.
                let front = to.fit.turn * Vec3::Z;
                lines.push(("front", super::tuple(front)));
            }
            if is_limb(&block.kind) && !block.has("material") {
                lines.extend(material.clone().map(|skin| ("material", skin)));
            }
            self.add_block(&block.kind, name, &lines)?;
        }
        let built = self.build().armature?;
        let is_there = |limb: &String| built.find(&format!("{limb}.0")).is_some();
        if !limbs.iter().all(is_there) {
            return None;
        }
        if let Some(side) = to.side {
            for limb in &limbs {
                self.also(|document| document.copy_across(limb, side))?;
            }
        }
        built.compile().ok()?;
        Some(Grafted { limbs })
    }

    /// The skin that a limb is written down with.
    fn material(&self, limb: &str) -> Option<String> {
        let creature = self.creature();
        let host = creature.parts.iter().find(|part| part.name == limb)?;
        let skin = host.properties.iter().find(|p| p.name == "material")?;
        Some(skin.steps.last()?.1.node.text())
    }

    /// Free names for the parts of a piece. In the middle of the body its own two sides
    /// stay two sides. On one side of it they are just two parts.
    pub(super) fn graft_names<'a>(
        &self,
        parts: impl Iterator<Item = &'a str>,
        side: Option<Side>,
    ) -> Option<Names> {
        let parts: Vec<&str> = parts.collect();
        let all: HashSet<&str> = parts.iter().copied().collect();
        let mut names = Names::new();
        let mut taken = Vec::new();
        for part in parts {
            if names.contains_key(part) {
                continue;
            }
            let twin = twin_name(part).filter(|twin| all.contains(&**twin));
            let own = Side::of(part);
            let stem = stem(part);
            let called = match (side, own, &twin) {
                (Some(side), ..) => Called::On(side),
                (None, Some(own), Some(_)) => Called::On(own),
                _ => Called::Alone,
            };
            let name = self.fresh_name_besides(stem, called, &taken)?;
            if let (None, Some(twin)) = (side, twin) {
                let other = twin_name(&name)?;
                taken.push(other.clone());
                names.insert(twin, other);
            }
            taken.push(name.clone());
            names.insert(part.to_owned(), name);
        }
        Some(names)
    }

    /// Copies what is on one limb, such as a claw on a finger, to all the limbs [`alike`].
    /// Those that have one from before get the new one instead. `mirrors` is whether pairs
    /// stay pairs. Returns how many limbs have a new one, or `None` if this file cannot do
    /// that, and leaves the creature as it was. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel).
    pub fn give_to_alike(&mut self, joint: &str, mirrors: bool) -> Option<usize> {
        self.cancel();
        let drag = self.start("");
        let given = self.try_giving(joint, mirrors);
        if given.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        given
    }

    fn try_giving(&mut self, joint: &str, mirrors: bool) -> Option<usize> {
        let (limb, _) = place(joint)?;
        let limb = limb.to_owned();
        let What::Parts(piece) = pieces::read("copy", &self.piece(joint, "copy")?).ok()? else {
            return None;
        };
        let body = self.build().armature?;
        let host = host_of(&body, &limb)?;
        let at = self.seat_of(&limb)?;
        let (_, way, thick) = spot(&body, &host, at)?;
        let twin = |limb: &str| twin_name(limb).filter(|_| mirrors);
        let is_pair = twin(&limb).is_some_and(|twin| host_of(&body, &twin).is_some());
        let mut done: HashSet<String> = HashSet::from([host.clone()]);
        done.extend(twin(&host).filter(|_| is_pair));
        for other in alike(&body, &host) {
            if done.contains(&other) {
                continue;
            }
            let there = twin(&other).filter(|there| has(&body, there));
            for limb_there in std::iter::once(&other).chain(&there) {
                self.take_off(&body, limb_there, &limb, at)?;
            }
            let (start, way_there, thick_there) = spot(&body, &other, at)?;
            let (from, t) = (format!("{other}.{}", at.floor()), at.fract() as f32);
            let next = format!("{other}.{}", at.floor() + 1.0);
            let to = Graft {
                from: &from,
                toward: (t > 0.0).then_some((&*next, t)),
                at: start,
                fit: Fit {
                    turn: arc(way, way_there),
                    size: thick_there / thick,
                },
                side: there.is_some().then(|| Side::of(&other)).flatten(),
            };
            self.also(|document| document.graft(&piece, &to))?;
            done.insert(other);
            done.extend(there);
        }
        Some(done.len() - 1)
    }

    /// Takes off what is on `host` at the same place as `limb` is on a limb like it, and is
    /// called the same but for its number.
    fn take_off(&mut self, body: &Armature, host: &str, limb: &str, at: f64) -> Option<()> {
        for old in limbs(body) {
            let is_it = host_of(body, &old).is_some_and(|its| its == host)
                && stem(&old) == stem(limb)
                && self
                    .seat_of(&old)
                    .is_some_and(|its| (its - at).abs() < 0.05);
            if is_it {
                self.also(|document| document.delete(&format!("{old}.0")))
                    .then_some(())?;
            }
        }
        Some(())
    }

    /// How far along the points of its parent a limb is.
    pub(super) fn seat_of(&self, limb: &str) -> Option<f64> {
        let creature = self.creature();
        let part = creature.parts.iter().find(|part| part.name == limb)?;
        let sliders = creature.slider_values(&mut Vec::new());
        let values = properties(part, &sliders, &mut Vec::new());
        let Value::Path(parent) = values.get("parent")? else {
            return None;
        };
        let host = parent.split('.').next()?;
        let built = creature.build().points;
        let count = built.iter().filter(|point| point.spline == host).count();
        parent_place(parent, count)
    }

    /// A limb with everything on it, as the text of a piece called `name`. `None` for the
    /// limb that the body starts with. What was carved into it is not in there.
    pub fn piece(&self, joint: &str, name: &str) -> Option<String> {
        let (limb, _) = place(joint)?;
        let creature = self.creature();
        let built = creature.build();
        let points = built.points.iter().filter(|point| point.spline == limb);
        let points: Vec<_> = points.collect();
        let (first, last) = (points.first()?, points.last()?);
        let parent = first.parent.as_deref()?;
        let parts = graft::all_on(&creature, HashSet::from([limb]));
        let limb = creature.parts.iter().find(|part| part.name == limb)?.name;
        let blocks = graft::blocks(&creature, &parts, |part| {
            (part.name == limb).then_some(Vec3::ZERO)
        });

        let host = built.points.iter().find(|point| point.joint == parent);
        let thick = host.map_or(first.radius, |host| host.radius);
        let out = (last.position - first.offset).try_normalize()?;
        let mut stems = (1..).map(|i| match i {
            1 => "body".to_owned(),
            i => format!("body{i}"),
        });
        let body = stems.find(|stem| !parts.contains(&**stem))?;
        let start = webs::offsets([-2.0 * thick * out, Vec3::ZERO].into_iter(), Vec3::ZERO);
        let mut text = format!(
            "creature {} {{\n  anatomy {{\n    // Stands for the body that this goes on.\n",
            super::word(name)
        );
        let mut write = |kind: &str, name: &str, lines: &[(&str, String)]| {
            text += &format!("    {kind} {name} {{\n");
            for (property, value) in lines {
                text += &format!("      {property} = {value}\n");
            }
            text += "    }\n";
        };
        let radius = super::rounded(thick).to_string();
        write("bone", &body, &[("points", start), ("radius", radius)]);
        let same = Fit::default();
        for block in &blocks {
            let (mut lines, points) = block.lines(&Names::new(), same);
            if block.hangs.is_some() {
                lines.insert(0, ("parent", format!("{body}.points[1]")));
                let points = webs::offsets(points.into_iter(), Vec3::ZERO);
                lines.insert(1, ("points", points));
            }
            write(&block.kind, &block.name, &lines);
        }
        text += "  }\n}\n";
        Some(text)
    }
}
