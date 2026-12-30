//! Putting ready-made pieces on the body, and making pieces of what is there.

use std::{collections::HashSet, sync::Arc};

use flesh_kernel::{Anchor, Armature, Field, Mat3, Pose, Quat, Quill, Scar, Side, Vec3, twin_name};

use super::{Called, Document, webs};
use crate::body::{is_limb, parent_place, place, properties};
use crate::carving;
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
    /// What was sculpted into the piece, where it is on the body, a stroke for each of its own.
    pub strokes: Vec<Vec<Scar>>,
}

/// What came of [`give_to_alike`](Document::give_to_alike).
#[derive(Clone, Debug, Default)]
pub struct Given {
    /// How many limbs have a new copy.
    pub count: usize,
    /// All strokes of the creature, with what was sculpted into the limb on every copy.
    pub strokes: Vec<Vec<Scar>>,
}

/// The names of all limbs and plates.
fn parts_of(body: &Armature) -> HashSet<String> {
    let plates = body.plates().iter().map(|plate| plate.name.to_string());
    limbs(body).into_iter().chain(plates).collect()
}

fn part_of(joint: &str) -> &str {
    // The segments of a bone have a slash.
    joint.split(['.', '/']).next().unwrap_or_default()
}

/// A stroke on a piece as it is on a body that calls its parts something else.
pub(super) fn carried(scar: &Scar, names: &Names, size: f32, flesh: &Field) -> Option<Scar> {
    let scar = scar.rehung(|anchor| {
        let part = part_of(&anchor.bone);
        let bone = format!("{}{}", names.get(part)?, &anchor.bone[part.len()..]);
        // On a solid limb it is told by how thick that is.
        let is_relative = flesh.plate(&bone).is_some_and(|plate| plate.is_limb);
        let mut coords = anchor.coords;
        coords.height *= if is_relative { 1.0 } else { size };
        Some(Anchor {
            bone: bone.into(),
            coords,
            weight: anchor.weight,
        })
    })?;
    let girth = scar.girth().map(|girth| girth * size);
    let scar = scar.with_width(scar.width() * size).with_girth(girth);
    let hair = scar.hair().map(|hair| hair.iter().map(|p| *p * size));
    let hair = hair.map(|hair| hair.collect());
    let row = scar.row().map(|row| {
        row.each(|quill| Quill {
            way: quill.way * size,
            ..quill
        })
    });
    let scar = row.map_or(scar.clone(), |row| scar.with_row(row));
    Some(hair.map_or(scar.clone(), |hair| scar.with_hair(hair)))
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

pub(super) fn count(body: &Armature, limb: &str) -> usize {
    let joints = (0..).map(|i| body.find(&format!("{limb}.{i}")));
    joints.take_while(Option::is_some).count()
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
    let others = limbs(body).into_iter().filter(|other| {
        other != limb
            && stem(other) == stem(limb)
            && host_of(body, other).as_ref() == Some(&host)
            && count(body, other) == count(body, limb)
    });
    others.collect()
}

/// Which place of the limb that it grows from a limb is on, counted in joints.
fn joint_of(body: &Armature, limb: &str) -> Option<f64> {
    let from = body.parent_of(body.find(&format!("{limb}.0"))?)?;
    Some(place(body.name(from))?.1)
}

/// The limbs that one limb grows from, from the nearest on.
fn hosts_of<'a>(body: &'a Armature, limb: &str) -> impl Iterator<Item = String> + 'a {
    std::iter::successors(host_of(body, limb), |host| host_of(body, host))
}

/// Whether two limbs in the same place on two others do the same there, such as the claws of
/// two fingers: they are called the same but for a number, or are as solid and have as many
/// joints.
fn is_same(body: &Armature, limb: &str, other: &str) -> bool {
    let solid = |limb: &str| {
        let end = body.find(&format!("{limb}.1"))?;
        Some((body.bone(end)?.solid >= 0.5, count(body, limb)))
    };
    stem(limb) == stem(other)
        || solid(limb).is_some_and(|(is_solid, _)| is_solid) && solid(limb) == solid(other)
}

/// The limbs that should have what the one that `limb` grows from has. Those that are
/// [`alike`], whatever is on them, and others nearby that already have something like `limb`
/// in the same place, such as the claw of a finger that has a name of its own.
pub fn alike_with(body: &Armature, limb: &str) -> Vec<String> {
    let Some(host) = host_of(body, limb) else {
        return Vec::new();
    };
    let mut found = alike(body, &host);
    // Fingers can grow from bones of the palm that only then come together.
    let near: Vec<_> = hosts_of(body, &host).take(2).collect();
    let trunk = limbs(body).into_iter().next();
    for other in limbs(body) {
        let there = host_of(body, &other).filter(|there| *there != host && !found.contains(there));
        let Some(there) = there else { continue };
        let is_near = hosts_of(body, &there)
            .take(2)
            .any(|its| near.contains(&its) && Some(&its) != trunk.as_ref());
        if is_near
            && is_same(body, limb, &other)
            && joint_of(body, limb) == joint_of(body, &other)
            && count(body, &host) == count(body, &there)
        {
            found.push(there);
        }
    }
    found
}

/// How to turn what is on one limb so that it is on another the same way. What bends like a
/// finger has the same side up.
fn turn_between(body: &Armature, [from, to]: [&str; 2], at: f64) -> Option<Quat> {
    let frame = |limb: &str| {
        let (_, way, _) = spot(body, limb, at)?;
        let point = |i: f64| {
            let joint = body.find(&format!("{limb}.{i}"))?;
            Some(body.joint_at_rest(joint).position)
        };
        let last = count(body, limb) as f64 - 1.0;
        let end = (at.floor() + 1.0).min(last);
        let before = point(end - 1.0)? - point(end - 2.0)?;
        let aside = before.try_normalize()?.cross(way);
        let is_bent = aside.length() > 0.08;
        let aside = aside.normalize_or_zero();
        is_bent.then(|| Quat::from_mat3(&Mat3::from_cols(aside, way, aside.cross(way))))
    };
    let ways = [spot(body, from, at)?.1, spot(body, to, at)?.1];
    let bent = frame(from).zip(frame(to));
    Some(match bent {
        Some((from, to)) => (to * from.inverse()).normalize(),
        None => arc(ways[0], ways[1]),
    })
}

/// A place on a limb: where it is at rest, which way the limb goes there, and how thick it
/// is.
pub(super) fn spot(body: &Armature, limb: &str, at: f64) -> Option<(Vec3, Vec3, f32)> {
    let joint = |i: f64| body.find(&format!("{limb}.{i}"));
    let point = |i: f64| Some(body.joint_at_rest(joint(i)?));
    let (here, t) = (at.floor(), at.fract() as f32);
    let a = point(here)?;
    let next = point(here + 1.0);
    let (at, radius) = match &next {
        Some(b) => (
            body.place_between(joint(here)?, joint(here + 1.0)?, t),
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
        self.graft_as(piece, to, None)
    }

    /// The same, where the first limb gets this name if it is free.
    fn graft_as(&mut self, piece: &Piece, to: &Graft<'_>, called: Option<&str>) -> Option<Grafted> {
        self.cancel();
        let drag = self.start("");
        let grafted = self.try_graft(piece, to, called);
        if grafted.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        grafted
    }

    fn try_graft(
        &mut self,
        piece: &Piece,
        to: &Graft<'_>,
        called: Option<&str>,
    ) -> Option<Grafted> {
        let (parent, host, seat) = self.socket(to.from, to.toward)?;
        let material = self.material(host);
        let hung = piece.blocks.iter().find(|block| block.hangs.is_some());
        let first = hung.map(|block| &*block.name).zip(called);
        let parts = piece.blocks.iter().map(|block| &*block.name);
        let names = self.graft_names(parts, to.side, first)?;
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
        let mut built = self.build().armature?;
        let is_there = |limb: &String| built.find(&format!("{limb}.0")).is_some();
        if !limbs.iter().all(is_there) {
            return None;
        }
        if let Some(side) = to.side {
            for limb in &limbs {
                self.also(|document| document.copy_across(limb, side))?;
            }
            built = self.build().armature?;
        }
        let flesh = built.compile().ok()?;
        let strokes = piece.strokes.iter().map(|stroke| {
            let own = stroke
                .iter()
                .filter_map(|scar| carried(scar, &names, to.fit.size, &flesh));
            let own: Vec<_> = own.collect();
            let twins = own.iter().filter(|_| to.side.is_some());
            let twins: Vec<_> = twins.filter_map(|scar| scar.twin(&built)).collect();
            own.into_iter().chain(twins).collect()
        });
        let strokes = strokes.collect();
        Some(Grafted { limbs, strokes })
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
    /// `first` is a part with the name that it gets if that is free.
    pub(super) fn graft_names<'a>(
        &self,
        parts: impl Iterator<Item = &'a str>,
        side: Option<Side>,
        first: Option<(&str, &str)>,
    ) -> Option<Names> {
        let parts: Vec<&str> = parts.collect();
        let all: HashSet<&str> = parts.iter().copied().collect();
        let mut names = Names::new();
        let mut taken = Vec::new();
        let creature = self.creature();
        let is_free = |name: &str| creature.parts.iter().all(|part| part.name != name);
        if let Some((part, name)) = first.filter(|(_, name)| is_free(name)) {
            taken.push(name.to_owned());
            names.insert(part.to_owned(), name.to_owned());
        }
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
    /// stay pairs. What was sculpted into it, which is in `strokes`, goes along. Returns `None`
    /// if this file cannot do that, and leaves the creature as it was. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel).
    pub fn give_to_alike(
        &mut self,
        joint: &str,
        mirrors: bool,
        strokes: &[Vec<Scar>],
    ) -> Option<Given> {
        self.cancel();
        let drag = self.start("");
        let given = self.try_giving(joint, mirrors, strokes);
        if given.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        given
    }

    fn try_giving(&mut self, joint: &str, mirrors: bool, strokes: &[Vec<Scar>]) -> Option<Given> {
        let (limb, _) = place(joint)?;
        let limb = limb.to_owned();
        let text = self.piece(joint, "copy", &[])?;
        let What::Parts(piece) = pieces::read("copy", &text).ok()? else {
            return None;
        };
        // As they are and not as they would be written down.
        let mut piece = Arc::into_inner(piece)?;
        piece.strokes = strokes.to_vec();
        let body = self.build().armature?;
        let host = host_of(&body, &limb)?;
        let at = self.seat_of(&limb)?;
        let (start, _, thick) = spot(&body, &host, at)?;
        let root = body.joint_at_rest(body.find(&format!("{limb}.0"))?);
        let off = root.position - start;
        let twin = |limb: &str| twin_name(limb).filter(|_| mirrors);
        let is_pair = twin(&limb).is_some_and(|twin| host_of(&body, &twin).is_some());
        let mut done: HashSet<String> = HashSet::from([host.clone()]);
        done.extend(twin(&host).filter(|_| is_pair));
        let mut strokes = strokes.to_vec();
        for other in alike_with(&body, &limb) {
            if done.contains(&other) {
                continue;
            }
            let there = twin(&other).filter(|there| has(&body, there));
            let before = parts_of(&self.build().armature?);
            let mut called = None;
            for limb_there in std::iter::once(&other).chain(&there) {
                let old = self.take_off(&body, limb_there, &limb, at)?;
                called = called.or(old);
            }
            let left = parts_of(&self.build().armature?);
            // The new ones can get the names of the old ones, but not what was sculpted there.
            let is_gone = |bone: &str| {
                let part = part_of(bone);
                before.contains(part) && !left.contains(part)
            };
            for stroke in &mut strokes {
                let kept = stroke.iter().filter_map(|scar| {
                    let mut bones = scar.points().iter().flatten().map(|anchor| &anchor.bone);
                    if !bones.any(|bone| is_gone(bone)) {
                        return Some(scar.clone());
                    }
                    scar.rehung(|anchor| (!is_gone(&anchor.bone)).then(|| anchor.clone()))
                });
                *stroke = kept.collect();
            }
            let (start, _, thick_there) = spot(&body, &other, at)?;
            let fit = Fit {
                turn: turn_between(&body, [&host, &other], at)?,
                size: thick_there / thick,
            };
            let (from, t) = (format!("{other}.{}", at.floor()), at.fract() as f32);
            let next = format!("{other}.{}", at.floor() + 1.0);
            let to = Graft {
                from: &from,
                toward: (t > 0.0).then_some((&*next, t)),
                at: start + fit.turn * off * fit.size,
                fit,
                side: there.is_some().then(|| Side::of(&other)).flatten(),
            };
            let grafted =
                self.also(|document| document.graft_as(&piece, &to, called.as_deref()))?;
            for (stroke, new) in strokes.iter_mut().zip(grafted.strokes) {
                stroke.extend(new);
            }
            done.insert(other);
            done.extend(there);
        }
        Some(Given {
            count: done.len() - 1,
            strokes,
        })
    }

    /// Takes off what is on `host` at the same place as `limb` is on a limb like it, and does
    /// the same there. Returns what the first of those was called, if there was one.
    fn take_off(
        &mut self,
        body: &Armature,
        host: &str,
        limb: &str,
        at: f64,
    ) -> Option<Option<String>> {
        let mut first = None;
        for old in limbs(body) {
            let is_it = host_of(body, &old).is_some_and(|its| its == host)
                && is_same(body, limb, &old)
                && self
                    .seat_of(&old)
                    .is_some_and(|its| (its - at).abs() < 0.05);
            if is_it {
                self.also(|document| document.delete(&format!("{old}.0")))
                    .then_some(())?;
                first = first.or(Some(old));
            }
        }
        Some(first)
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
    /// limb that the body starts with. What was sculpted into it, out of `strokes`, goes along,
    /// but not what was painted on masks, which another creature need not have.
    pub fn piece(&self, joint: &str, name: &str, strokes: &[Vec<Scar>]) -> Option<String> {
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
        let is_on_it = |anchor: &Anchor| parts.contains(part_of(&anchor.bone));
        let strokes = strokes.iter().map(|stroke| {
            let shapes = stroke.iter().filter(|scar| scar.mask().is_none());
            let on_it = shapes
                .filter_map(|scar| scar.rehung(|a| is_on_it(a).then(|| a.clone())))
                .map(|scar| scar.on_slider(None));
            on_it.collect::<Vec<_>>()
        });
        let strokes = strokes.filter(|stroke| !stroke.is_empty());
        text += &carving::block_of(strokes.collect());
        Some(text)
    }
}
