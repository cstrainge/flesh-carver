//! Splitting a limb in two along its length.

use std::collections::{BTreeMap, BTreeSet};

use flesh_kernel::{Armature, Field, Side, Vec3, twin_name};
use flesh_syntax::ast::{Expr, Primitive};
use flesh_syntax::{Edit, Node, Num, Token, Tree};

use super::across::{name_of, parts_in};
use super::points::PER_POINT;
use super::{Called, Document, corners, last_line, rounded};
use crate::body::place;
use crate::library::creatures;
use crate::{Body, Handle};

/// How thick each half is, so that both together are about as much flesh as before.
const THIN: f32 = 0.72;
/// How far each half is from where the middle was, compared with how thick that was.
const APART: f32 = 0.5;
/// The same at the very start of the limb, where the halves still look like one.
const APART_AT_START: f32 = 0.15;
/// How softly the halves join the body, at least, compared with how thick they are. A limb
/// that was fitted to the body without any melting would leave a ledge around its root.
const SOFT: f32 = 1.0;
/// What is nearer to the cut than this, compared with how thick it is, gets cut too.
const MIDDLE: f32 = 0.5;

/// How to split a limb.
#[derive(Clone, Copy, Debug)]
pub struct Cleave<'a> {
    /// Both halves start here. All before it stays whole.
    pub joint: &'a str,
    /// From the half that keeps its names to the new one. The cut is square to it.
    pub across: Vec3,
    /// How far the halves go apart, compared with how long they are.
    pub spread: f32,
    /// What came of doing the same on the other side of the body.
    pub twin: Option<&'a Cleft>,
}

/// What became of a limb that was split.
#[derive(Clone, Debug, Default)]
pub struct Cleft {
    across: Vec3,
    /// Limbs that are two now.
    limbs: BTreeMap<String, Half>,
    /// The names of other parts that are there twice, with those of the new ones.
    others: BTreeMap<String, String>,
    /// Parts that go with the new half, and those that were in the way.
    moved: Vec<String>,
    cut: Vec<String>,
}

/// The new half of a limb.
#[derive(Clone, Debug)]
struct Half {
    name: String,
    /// The point where it starts.
    from: usize,
    /// The points of the limb from there on, before it was split.
    line: Vec<Vec3>,
}

/// Which half something goes with.
#[derive(Clone, Copy, Debug, PartialEq)]
enum With {
    Old,
    New,
    Both,
    /// It held the halves together.
    Neither,
}

impl Cleft {
    /// What a joint, a bone or another part is called on the new half. `None` if there is
    /// only one of it.
    pub fn copy_of(&self, name: &str) -> Option<String> {
        let (part, rest) = name.split_at(name.find('.').unwrap_or(name.len()));
        if let Some(other) = self.others.get(part) {
            return Some(format!("{other}{rest}"));
        }
        let half = self.limbs.get(part)?;
        let mut words = rest.splitn(3, '.').skip(1);
        let Some(point) = words.next() else {
            return Some(half.name.clone());
        };
        let point = point.parse::<usize>().ok()?;
        let step = words.next();
        let is_there = point > half.from || half.from == 0;
        (is_there || (point == half.from && step.is_some())).then(|| {
            let step = step.map_or(String::new(), |step| format!(".{step}"));
            format!("{}.{}{step}", half.name, point - half.from)
        })
    }

    /// Whether a place at rest on or near a bone went with the new half. `None` if that bone
    /// was not split.
    pub fn is_on_copy(&self, bone: &str, p: Vec3) -> Option<bool> {
        self.copy_of(bone)?;
        let half = self.limbs.get(bone.split('.').next()?)?;
        Some(beside(&half.line, self.across, p) > 0.0)
    }

    /// The first joint of the new half.
    pub fn first(&self, limb: &str) -> Option<String> {
        Some(format!("{}.0", self.limbs.get(limb)?.name))
    }

    /// The name of the other one of a part that is there twice.
    fn part_copy(&self, part: &str) -> Option<&str> {
        let limb = self.limbs.get(part).map(|half| &half.name);
        limb.or(self.others.get(part)).map(|name| &**name)
    }

    fn with(&self, name: &str) -> With {
        let (part, at) = place(name).unwrap_or((name, 0.0));
        let part = part.split('.').next().unwrap_or_default();
        if self.moved.iter().any(|moved| moved == part) {
            return With::New;
        }
        match self.limbs.get(part) {
            Some(half) if half.from == 0 || at > half.from as f64 => With::Both,
            _ if self.others.contains_key(part) => With::Both,
            _ => With::Old,
        }
    }

    /// Which half a part goes with that is on a bone, by where it is.
    fn side(&self, home: &str, p: Vec3, near: f32) -> With {
        if self.with(home) != With::Both {
            return self.with(home);
        }
        let limb = home.split('.').next().and_then(|limb| self.limbs.get(limb));
        let beside = limb.map_or(0.0, |half| beside(&half.line, self.across, p));
        if beside.abs() < near {
            With::Both
        } else if beside > 0.0 {
            With::New
        } else {
            With::Old
        }
    }
}

/// How far a point is from a line of points, one way.
fn beside(line: &[Vec3], across: Vec3, p: Vec3) -> f32 {
    let on_bone = |ends: &[Vec3]| {
        let way = ends[1] - ends[0];
        let t = (p - ends[0]).dot(way) / way.length_squared().max(1e-12);
        ends[0] + way * t.clamp(0.0, 1.0)
    };
    let near = line.windows(2).map(on_bone);
    let near = near.min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
    (p - near.unwrap_or(line[0])).dot(across)
}

impl Document {
    /// The way across a limb that splits it best from a joint on: between what grows from
    /// it, such as fingers, or else across its broad side. `None` if there is nothing to
    /// split.
    pub fn grain(&self, joint: &str) -> Option<Vec3> {
        let body = self.build();
        let armature = body.armature.as_ref()?;
        let first = body.points.iter().find(|h| h.joint == joint)?;
        let limb = limb_of(&body, &first.spline);
        let last = limb.last()?;
        if first.index >= last.index || first.spline == root(armature)? {
            return None;
        }
        let axis = (last.position - first.position).try_normalize()?;
        let ways: Vec<Vec3> = children(&body, &first.spline)
            .filter(|(at, _)| *at > first.index as f64)
            .map(|(_, child)| (middle(&child) - child[0].offset).reject_from_normalized(axis))
            .collect();
        let pairs = ways.iter().flat_map(|a| ways.iter().map(move |b| *a - *b));
        let widest = pairs.max_by(|a, b| a.length().total_cmp(&b.length()));
        if let Some(way) = widest.filter(|way| way.length() > 0.5 * last.radius) {
            return Some(way.normalize());
        }
        let bone = armature.bone(armature.find(&last.joint)?)?;
        let side = axis.cross(bone.front).try_normalize()?;
        Some(if last.aspect < 0.95 {
            axis.cross(side)
        } else {
            side
        })
    }

    /// Splits a limb in two from a joint on. What is on it goes with the half that it is on,
    /// and what is right in the middle is split as well, or there twice. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, for the last joint of a limb, for
    /// the one that all others grow from, and for one that this file cannot split.
    pub fn cleave(&mut self, cleave: &Cleave<'_>) -> Option<Cleft> {
        self.cancel();
        let drag = self.start("");
        let cleft = self.try_cleave(cleave);
        if cleft.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        cleft
    }

    /// Splits a limb in the middle of the body into a left and a right one that mirror each
    /// other from then on. What is on one side of it comes back on the other. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel). Returns what became of the
    /// left half and of the right one.
    ///
    /// Returns `None`, and leaves the creature as it was, where [`cleave`](Self::cleave)
    /// does, and if there is something on the right that has no counterpart on the left.
    pub fn cleave_middle(&mut self, joint: &str, spread: f32) -> Option<[Cleft; 2]> {
        self.cancel();
        let drag = self.start("");
        let clefts = self.try_middle(joint, spread);
        if clefts.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        clefts
    }

    fn try_middle(&mut self, joint: &str, spread: f32) -> Option<[Cleft; 2]> {
        let old = all_parts(&self.build());
        let mut left = self.try_cleave(&Cleave {
            joint,
            across: Vec3::X,
            spread,
            twin: None,
        })?;
        // The half on the right makes way for what the left one looks like in the mirror.
        let (limb, point) = joint.rsplit_once('.')?;
        let next = format!("{limb}.{}", point.parse::<usize>().ok()? + 1);
        self.also(|document| document.delete(&next)).then_some(())?;
        let half = left.limbs.get(limb)?.name.clone();
        let names = self.also(|document| document.copy_across(&half, Side::Left))?;

        // What was in the middle is there twice, and has a new name on either side.
        for name in left.others.values_mut() {
            *name = names.get(name)?.clone();
        }
        for half in left.limbs.values_mut() {
            half.name = names.get(&half.name)?.clone();
        }
        let is_new = |part: &String| {
            let mut own = left.limbs.values().map(|half| &half.name);
            own.any(|name| name == part) || left.others.values().any(|name| name == part)
        };
        // So has what was only on the left.
        let alone = names.iter().filter(|(old, new)| old != new && !is_new(new));
        let alone: Vec<_> = alone.map(|(a, b)| (a.clone(), b.clone())).collect();
        left.others.extend(alone);
        let mut right = left.clone();
        right.across = -left.across;
        for name in right.others.values_mut() {
            *name = twin_name(name)?;
        }
        for half in right.limbs.values_mut() {
            half.name = twin_name(&half.name)?;
        }
        let now = all_parts(&self.build());
        let is_there = |name: &String| now.contains(name) || left.part_copy(name).is_some();
        old.iter().all(is_there).then_some([left, right])
    }

    fn try_cleave(&mut self, cleave: &Cleave<'_>) -> Option<Cleft> {
        let before = self.build();
        let old = before.armature.as_ref()?;
        let flesh = old.compile().ok()?;
        let first = before.points.iter().find(|h| h.joint == cleave.joint)?;
        if first.spline == root(old)? {
            return None;
        }
        let mut cleft = Cleft {
            across: cleave.across.try_normalize()?,
            ..Cleft::default()
        };
        let mut taken = Vec::new();
        self.sort_limbs(
            &before,
            &first.spline,
            first.index,
            cleave,
            &mut cleft,
            &mut taken,
        )?;
        self.sort_others(old, &flesh, cleave, &mut cleft, &mut taken)?;

        let tree = self.halved(&before, &cleft, cleave)?;
        self.set_tree(tree);
        self.lay_on_halves(old, &cleft)?;

        // Nothing got lost, and nothing else moved.
        let after = self.build();
        let new = after.armature.as_ref()?;
        let is_there = |name: &str| after.points.iter().any(|h| h.joint == name);
        let all_there = before.points.iter().all(|h| {
            is_there(&h.joint) && cleft.copy_of(&h.joint).is_none_or(|name| is_there(&name))
        });
        let stays = before.points.iter().all(|h| {
            let mut points = after.points.iter();
            let now = points.find(|now| now.joint == h.joint);
            cleft.limbs.contains_key(&h.spline)
                || hangs_from(&before, h, &cleft)
                || now.is_some_and(|now| now.position.distance(h.position) < 1e-3)
        });
        let twice = |names: &mut dyn Iterator<Item = String>| {
            let copies = names.map(|name| 1 + usize::from(cleft.others.contains_key(&name)));
            copies.sum::<usize>()
        };
        let is_whole = new.plates().len() >= old.plates().len()
            && new.eyes().len() == old.eyes().len()
            && new.heads().len()
                == twice(&mut old.heads().iter().map(|head| head.name.to_string()))
            && new.straps().len()
                == twice(&mut old.straps().iter().map(|strap| strap.name.to_string()))
            && after.notices.len() <= before.notices.len();
        (all_there && stays && is_whole).then_some(cleft)
    }

    /// Finds out which limbs are cut, and what goes with which half.
    fn sort_limbs(
        &self,
        body: &Body,
        limb: &str,
        from: usize,
        cleave: &Cleave<'_>,
        cleft: &mut Cleft,
        taken: &mut Vec<String>,
    ) -> Option<()> {
        let points = limb_of(body, limb);
        let line: Vec<Vec3> = points[from..].iter().map(|h| h.position).collect();
        if line.len() < 2 {
            return None;
        }
        let name = self.copy_name(limb, cleave, taken)?;
        let half = Half { name, from, line };
        cleft.limbs.insert(limb.to_owned(), half);
        let all: Vec<_> = children(body, limb).collect();
        for (at, child) in &all {
            if from > 0 && *at <= from as f64 {
                continue;
            }
            // From where it is attached, on the way out.
            let way = |child: &[&Handle]| middle(child) - child[0].offset;
            // A hand that bends away from its arm is still shared out between its fingers.
            let group = all.iter().filter(|(other, _)| other == at);
            let group: Vec<Vec3> = group.map(|(_, child)| way(child)).collect();
            let across = match group.len() {
                0 | 1 => cleft.across,
                _ => {
                    let on = group.iter().sum::<Vec3>().normalize_or_zero();
                    let square = cleft.across - on * cleft.across.dot(on);
                    square.try_normalize().unwrap_or(cleft.across)
                }
            };
            let beside = way(child).dot(across);
            if beside.abs() < MIDDLE * child[0].radius && child.len() > 1 {
                self.sort_limbs(body, &child[0].spline, 0, cleave, cleft, taken)?;
            } else if beside > 0.0 {
                move_all(body, &child[0].spline, cleft);
            }
        }
        Some(())
    }

    /// The same for all that is on them.
    fn sort_others(
        &self,
        old: &Armature,
        flesh: &Field,
        cleave: &Cleave<'_>,
        cleft: &mut Cleft,
        taken: &mut Vec<String>,
    ) -> Option<()> {
        let mut found: Vec<(String, With)> = Vec::new();
        for plate in old.plates() {
            let posed = flesh.plate(&plate.name)?;
            let with = cleft.side(&plate.home, posed.center, 0.0);
            found.push((plate.name.to_string(), with));
        }
        for (eye, posed) in old.eyes().iter().zip(flesh.eyes()) {
            let with = cleft.side(&eye.home, posed.center, 0.0);
            found.push((eye.name.to_string(), with));
        }
        for head in old.heads() {
            found.push((head.name.to_string(), cleft.with(&head.home)));
        }
        for strap in old.straps() {
            let ends = strap.ends.iter().map(|end| {
                let seat = old.seat_at_rest(flesh, &end.home, end.along)?;
                let near = MIDDLE
                    * flesh.part(&end.home).map_or(0.0, |part| {
                        let bone = &part.rest;
                        (seat.at - bone.start().lerp(bone.end(), end.along)).length()
                    });
                let near = near.max(MIDDLE * strap.thickness);
                Some(cleft.side(&end.home, seat.outside(end.offset), near))
            });
            let ends = ends.collect::<Option<Vec<_>>>()?;
            // One end that is clearly on a half takes the other one along.
            let on_limb = ends.iter().zip(&strap.ends);
            let on_limb = on_limb.filter(|(_, end)| cleft.with(&end.home) != With::Old);
            let on_limb: Vec<With> = on_limb.map(|(with, _)| *with).collect();
            let decided = on_limb.iter().find(|with| **with != With::Both);
            let with = match (decided, on_limb.is_empty()) {
                (_, true) => With::Old,
                (Some(with), _) => *with,
                (None, _) => With::Both,
            };
            found.push((strap.name.to_string(), with));
        }
        for web in old.webs() {
            let homes = web.sides.iter().flatten().map(|spot| {
                let limb = place(&spot.home).map_or("", |(limb, _)| limb);
                (cleft.with(&spot.home), limb)
            });
            let homes: Vec<_> = homes.collect();
            let is_on = |with: With| homes.iter().any(|(on, _)| *on == with);
            let with = match (is_on(With::Old), is_on(With::New), is_on(With::Both)) {
                (true, true, _) => With::Neither,
                (true, false, _) => With::Old,
                (false, true, _) => With::New,
                _ => With::Both,
            };
            found.push((web.name.to_string(), with));
        }
        for (name, with) in found {
            match with {
                With::Old => {}
                With::New => cleft.moved.push(name),
                With::Neither => cleft.cut.push(name),
                With::Both => {
                    let copy = self.copy_name(&name, cleave, taken)?;
                    cleft.others.insert(name, copy);
                }
            }
        }
        Some(())
    }

    /// A name for the copy of a part, on the same side of the body.
    fn copy_name(
        &self,
        part: &str,
        cleave: &Cleave<'_>,
        taken: &mut Vec<String>,
    ) -> Option<String> {
        let twin = twin_name(part);
        let copied = twin.and_then(|twin| cleave.twin?.part_copy(&twin).map(str::to_owned));
        let side = Side::of(part);
        let stem = side.map_or(part, |side| part.trim_end_matches(side.ending()));
        let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit());
        let called = match (&copied, side) {
            (Some(copy), _) => Called::TwinOf(copy),
            (None, Some(side)) => Called::On(side),
            (None, None) => Called::Alone,
        };
        let name = self.fresh_name_besides(stem, called, taken)?;
        taken.push(name.clone());
        Some(name)
    }

    /// The file with both halves.
    fn halved(&self, before: &Body, cleft: &Cleft, cleave: &Cleave<'_>) -> Option<Tree> {
        let tree = self.tree();
        let view = creatures(tree).find(|c| c.name() == Some(&self.name))?;
        let start = cleave.joint.split('.').next()?;
        let mut edits = Vec::new();
        let mut found = 0;
        let mut taken: Vec<String> = Vec::new();
        for block in view.primitives() {
            let Some(name) = block.name() else {
                continue;
            };
            if cleft.cut.iter().any(|cut| cut == name) {
                edits.push(Edit::remove(block.node()));
                continue;
            }
            // Mentions of what was split, as the new half would say it.
            let mut mentions = Vec::new();
            for line in block.properties() {
                mentions.extend(line.value().into_iter().flat_map(|v| copied(v, cleft)));
            }
            if cleft.moved.iter().any(|moved| moved == name) {
                edits.extend(mentions);
                continue;
            }
            if let Some(half) = cleft.limbs.get(name) {
                let spread = (name == start).then_some(cleave.spread);
                let points = limb_of(before, name);
                let [old, new] = halves(&points, half.from, cleft.across, spread);
                edits.extend(thinned(block, &points, 0, &old)?);
                let mut changes = thinned(block, &points, half.from, &new)?;
                let soft = rounded(SOFT * points[half.from].radius);
                let is_hard = last_line(block, "softness")
                    .and_then(|line| line.value()?.text().parse::<f32>().ok())
                    .is_some_and(|softness| softness < soft as f32);
                if name == start && is_hard {
                    let soften = || {
                        let soft = Num::from(soft).to_string();
                        Edit::set_property(block.node(), "softness", soft)
                    };
                    changes.push(soften()?);
                    if half.from == 0 {
                        edits.push(soften()?);
                    }
                }
                changes.push(Edit::rename(name_of(block)?, &half.name)?);
                if half.from > 0 {
                    let parent = last_line(block, "parent")?.value()?;
                    changes.push(Edit::replace(
                        parent,
                        format!("{name}.points[{}]", half.from),
                    )?);
                } else {
                    changes.extend(mentions);
                }
                edits.push(Edit::copy(block.node(), changes)?);
                found += 1;
                continue;
            }
            if let Some(copy) = cleft.others.get(name) {
                let mut changes = mentions;
                changes.push(Edit::rename(name_of(block)?, copy)?);
                edits.push(Edit::copy(block.node(), changes)?);
                found += 1;
                continue;
            }
            // What holds or moves the limb does the same to the new half.
            let is_string = block.kind() == Some("string");
            if mentions.is_empty() || !(is_string || block.kind() == Some("fuse")) {
                continue;
            }
            let mut changes = Vec::new();
            if is_string {
                let to = last_line(block, "to")?.value()?;
                let own = match to.expr()? {
                    Expr::List(items) => items,
                    _ => vec![to],
                };
                let own: Vec<_> = own
                    .into_iter()
                    .filter_map(|item| said(item, cleft))
                    .collect();
                if own.is_empty() {
                    continue;
                }
                changes.push(Edit::replace(to, format!("[{}]", own.join(", ")))?);
                let from = last_line(block, "from").and_then(|line| line.value());
                if let Some(from) = from
                    && let Some(text) = said(from, cleft)
                {
                    changes.push(Edit::replace(from, text)?);
                }
            } else {
                changes.extend(mentions);
            }
            let copy = self.copy_name(
                name,
                &Cleave {
                    twin: None,
                    ..*cleave
                },
                &mut taken,
            )?;
            changes.push(Edit::rename(name_of(block)?, &copy)?);
            edits.push(Edit::copy(block.node(), changes)?);
        }
        // Anything else comes from a base, or is in two pieces.
        let wanted = cleft.limbs.len() + cleft.others.len();
        (found == wanted).then(|| tree.apply(edits).ok())?
    }

    /// Brings what lies on the skin of the halves down onto it.
    fn lay_on_halves(&mut self, old: &Armature, cleft: &Cleft) -> Option<()> {
        let body = self.build().armature?;
        let is_on = |home: &str| {
            let limb = home.split('.').next().unwrap_or_default();
            cleft.with(home) == With::Both || cleft.limbs.values().any(|half| half.name == limb)
        };
        let thin = |p: Vec3| p * Vec3::new(THIN, 1.0, THIN);
        for plate in body.plates().iter().filter(|plate| is_on(&plate.home)) {
            let mut plate = plate.clone();
            plate.outline.iter_mut().for_each(|p| *p = thin(*p));
            self.also(|document| document.set_plate(&plate))
                .then_some(())?;
        }
        for strap in body.straps() {
            let is_new = !old.straps().iter().any(|other| other.name == strap.name);
            if !is_new && !strap.ends.iter().any(|end| is_on(&end.home)) {
                continue;
            }
            let mut strap = strap.clone();
            for end in &mut strap.ends {
                if is_on(&end.home) {
                    end.offset = thin(end.offset);
                }
            }
            self.also(|document| document.set_strap(&strap))
                .then_some(())?;
        }
        Some(())
    }
}

/// The names of all limbs, plates, eyes, heads and muscles.
fn all_parts(body: &Body) -> BTreeSet<String> {
    let limbs = body.points.iter().map(|point| point.spline.clone());
    let others = body.armature.iter().flat_map(|body| {
        let plates = body.plates().iter().map(|plate| plate.name.to_string());
        let eyes = body.eyes().iter().map(|eye| eye.name.to_string());
        let heads = body.heads().iter().map(|head| head.name.to_string());
        let straps = body.straps().iter().map(|strap| strap.name.to_string());
        plates.chain(eyes).chain(heads).chain(straps)
    });
    limbs.chain(others).collect()
}

/// The limb that all others grow from.
fn root(body: &Armature) -> Option<&str> {
    Some(place(body.name(Armature::ROOT))?.0)
}

fn limb_of<'a>(body: &'a Body, limb: &str) -> Vec<&'a Handle> {
    body.points.iter().filter(|h| h.spline == limb).collect()
}

/// The limbs that grow from a limb, and how far along its points.
fn children<'a>(body: &'a Body, limb: &str) -> impl Iterator<Item = (f64, Vec<&'a Handle>)> {
    let starts = body.points.iter().filter(|h| h.index == 0);
    starts.filter_map(move |start| {
        let (host, at) = place(start.parent.as_deref()?)?;
        (host == limb).then(|| (at, limb_of(body, &start.spline)))
    })
}

fn middle(limb: &[&Handle]) -> Vec3 {
    limb.iter().map(|h| h.position).sum::<Vec3>() / limb.len() as f32
}

fn move_all(body: &Body, limb: &str, cleft: &mut Cleft) {
    cleft.moved.push(limb.to_owned());
    let all: Vec<_> = children(body, limb).collect();
    for (_, child) in all {
        move_all(body, &child[0].spline, cleft);
    }
}

/// Whether a point is on something that grows from what was split.
fn hangs_from(body: &Body, point: &Handle, cleft: &Cleft) -> bool {
    let mut limb = &point.spline;
    loop {
        if cleft.limbs.contains_key(limb) {
            return true;
        }
        let start = body
            .points
            .iter()
            .find(|h| h.spline == *limb && h.index == 0);
        let Some(host) = start.and_then(|h| h.parent.as_deref()) else {
            return false;
        };
        let host = host.split('.').next().unwrap_or_default();
        let Some(host) = body.points.iter().find(|h| h.spline == host) else {
            return false;
        };
        limb = &host.spline;
    }
}

/// The points and thicknesses of both halves of a limb. The new one starts at `from`. How
/// far they spread is `None` for a limb on one that was split.
fn halves(
    points: &[&Handle],
    from: usize,
    across: Vec3,
    spread: Option<f32>,
) -> [Vec<(Vec3, f32)>; 2] {
    let mut along = 0.0;
    let mut old = Vec::new();
    let mut new = Vec::new();
    for (i, point) in points.iter().enumerate() {
        if i > from {
            along += point.position.distance(points[i - 1].position);
        }
        let is_split = i > from || from == 0;
        // The root keeps its shape, so that there is no gap in the body around it.
        let is_root = i == 0 && spread.is_some();
        let apart = if is_root { APART_AT_START } else { APART };
        let by = match is_split {
            true => across * (apart * point.radius + spread.unwrap_or(0.0) * along),
            false => Vec3::ZERO,
        };
        let place = point.position - point.offset;
        let thin = if is_root { 1.0 } else { THIN } * point.radius;
        old.push((place - by, if is_split { thin } else { point.radius }));
        if i >= from {
            // It grows from the last whole point.
            let origin = match from {
                0 => point.offset,
                _ => points[from].position,
            };
            new.push((point.position + by - origin, thin));
        }
    }
    [old, new]
}

/// Edits that give a limb these points and thicknesses. It starts at the point `from` of
/// the one in the block.
fn thinned(
    block: Primitive<'_>,
    points: &[&Handle],
    from: usize,
    line: &[(Vec3, f32)],
) -> Option<Vec<Edit>> {
    let places: Vec<_> = line.iter().map(|(place, _)| *place).collect();
    let radii = line.iter().map(|(_, r)| Num::from(rounded(*r)).to_string());
    let radii: Vec<_> = radii.collect();
    let mut edits = vec![Edit::replace(
        last_line(block, "points")?.value()?,
        corners(&places),
    )?];
    let radii = format!("[{}]", radii.join(", "));
    edits.push(Edit::set_property(block.node(), "radius", radii)?);
    if from == 0 {
        return Some(edits);
    }
    let bones = points.len() - 1 - from;
    edits.extend(super::contours::respread(
        block,
        points.len(),
        bones,
        |at| at + from as f64,
    )?);
    let lists = PER_POINT.iter().map(|property| (*property, points.len()));
    // These have one number for each bone.
    let on_bones = ["muscle", "bulge_at"].map(|property| (property, points.len() - 1));
    for (property, count) in lists.chain(on_bones) {
        let line = last_line(block, property).filter(|_| !matches!(property, "points" | "radius"));
        let Some(value) = line.and_then(|line| line.value()) else {
            continue;
        };
        if let Some(Expr::List(items)) = value.expr() {
            let items: Vec<_> = items.iter().map(|item| item.text()).collect();
            if property == "turns" && items.len() <= from {
                edits.push(Edit::replace(value, "[free]")?);
            } else if items.len() == count || matches!(property, "turns" | "muscle" | "bulge_at") {
                let own = items.get(from..).unwrap_or_default();
                edits.push(Edit::replace(value, format!("[{}]", own.join(", ")))?);
            }
        }
    }
    Some(edits)
}

/// Edits to the mentions in a value of limbs and parts that are there twice, so that they
/// mean the new one.
fn copied(value: Node<'_>, cleft: &Cleft) -> Vec<Edit> {
    if let Some((name, index)) = spot(value) {
        let from = cleft.limbs.get(name.text()).map_or(0, |half| half.from);
        let mut edits = Vec::new();
        if from > 0 {
            let at = index.text().parse::<f64>().unwrap_or(0.0) - from as f64;
            if at <= 0.0 {
                // That is on the piece that is still whole.
                return edits;
            }
            edits.extend(Edit::replace(index, Num::from(at).to_string()));
        }
        let copy = cleft.part_copy(name.text());
        edits.extend(copy.and_then(|copy| Edit::rename(name, copy)));
        return edits;
    }
    if let Some(Expr::Name(name)) = value.expr() {
        let copy = cleft.part_copy(name);
        let token = parts_in(value).into_iter().next();
        let edit = copy
            .zip(token)
            .and_then(|(copy, name)| Edit::rename(name, copy));
        return edit.into_iter().collect();
    }
    let within = value.children().flat_map(|child| copied(child, cleft));
    within.collect()
}

/// The name and the number in `spine.points[1.5]`.
fn spot(value: Node<'_>) -> Option<(Token<'_>, Node<'_>)> {
    let Expr::Index { base, index } = value.expr()? else {
        return None;
    };
    let Expr::Field { name: "points", .. } = base.expr()? else {
        return None;
    };
    Some((*parts_in(base).first()?, index))
}

/// A mention of a part or a place on it, as the new half would say it. `None` if it is not
/// there twice.
fn said(item: Node<'_>, cleft: &Cleft) -> Option<String> {
    let text = item.text().to_string();
    let Some((name, index)) = spot(item) else {
        let part = parts_in(item).first()?.text();
        return Some(text.replacen(part, cleft.part_copy(part)?, 1));
    };
    let copy = cleft.part_copy(name.text())?;
    let from = cleft.limbs.get(name.text()).map_or(0, |half| half.from);
    let at = index.text().parse::<f64>().ok()? - from as f64;
    (from == 0 || at > 0.0).then(|| format!("{copy}.points[{}]", Num::from(at)))
}
