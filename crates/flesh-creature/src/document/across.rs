//! Copying a part to the other side of the body.

use std::collections::{HashMap, HashSet};

use flesh_kernel::{Armature, JointId, Side, Vec3, mirrored, twin_name};
use flesh_syntax::ast::{Expr, Primitive};
use flesh_syntax::{Edit, Kind, Node, Num, Token, Tree};

use super::{Called, Document, names, own_block, turns_text};
use crate::Body;
use crate::body::place;
use crate::library::creatures;

/// Properties that hold places, and are flipped on the other side.
pub(super) const PLACES: [&str; 5] = ["points", "outline", "from_offsets", "to_offsets", "edge"];
/// The same for properties that hold only one.
pub(super) const OFFSETS: [&str; 9] = [
    "at",
    "pull",
    "from_offset",
    "to_offset",
    "front",
    "lift",
    "toward",
    "hook",
    "up",
];
/// Properties with names that never stand for a part.
pub(crate) const NO_PARTS: [&str; 8] = [
    "material",
    "inner_material",
    "mask",
    "turns",
    "export",
    "edit",
    "shape",
    "pupil",
];

/// Old names of parts, with their new ones.
type Names = HashMap<String, String>;

/// The part to copy to the other side of `body` so that a joint, a plate or a strap gets a twin.
/// That is the limb it is on, or the first one on the way there that has none. `None`
/// if it has a twin, or is in the middle.
pub fn lone(body: &Armature, name: &str) -> Option<String> {
    if body.twin(name).is_some() {
        return None;
    }
    if let Some(strap) = body.straps().iter().find(|strap| *strap.name == *name) {
        let mut homes = strap.ends.iter().map(|end| &*end.home);
        return match homes.find(|home| body.twin(home).is_none()) {
            Some(home) => lone(body, home),
            None => strap.twin(body).map(|_| name.to_owned()),
        };
    }
    if let Some(web) = body.webs().iter().find(|web| *web.name == *name) {
        let mut homes = web.sides.iter().flatten().map(|spot| &*spot.home);
        return match homes.find(|home| body.twin(home).is_none()) {
            Some(home) => lone(body, home),
            None => web.twin(body).map(|_| name.to_owned()),
        };
    }
    let plate = body.plates().iter().find(|plate| *plate.name == *name);
    if let Some(plate) = plate
        && body.twin(&plate.home).is_some()
    {
        return Some(name.to_owned());
    }
    let mut joint = body.find(plate.map_or(name, |plate| &plate.home))?;
    let mut host = body.parent_of(joint)?;
    while body.twin(body.name(host)).is_none() {
        joint = host;
        host = body.parent_of(joint)?;
    }
    let (limb, _) = place(body.name(joint))?;
    let (host, at) = place(body.name(host))?;
    let (root, _) = place(body.name(Armature::ROOT))?;
    // A limb that leaves the middle halfway cannot be on both sides.
    (limb != root && (host != limb || at == 0.0)).then(|| limb.to_owned())
}

/// What a joint or part is called after its part got a new name.
pub(super) fn renamed(name: &str, names: &Names) -> Option<String> {
    let part = name.split(['.', '/']).next()?;
    Some(format!("{}{}", names.get(part)?, &name[part.len()..]))
}

impl Document {
    /// Copies a part that [`lone`] found to the other side, with all that is on it. The
    /// part and what is on it get names that end in `side`, where they are, so that the
    /// two sides belong together from then on. Returns those names by the old ones.
    /// Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if some of it cannot be
    /// copied, such as a part that this file inherits.
    pub fn copy_across(&mut self, part: &str, side: Side) -> Option<Names> {
        self.cancel();
        let drag = self.start("");
        let copied = self.try_copy(part, side);
        if copied.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        copied
    }

    fn try_copy(&mut self, part: &str, side: Side) -> Option<Names> {
        let before = self.build();
        let named = self.sided(&on_part(&before, part), side)?;
        let tree = with_copies(self.tree(), &self.name, &before, &named)?;
        self.set_tree(tree);
        let after = self.build();
        if !is_copied(&before, &after, &named) {
            return None;
        }
        self.copy_strings(&after, &named, side)?;
        self.copy_fuses(&after, &named)?;
        self.copy_expressions(&after, &named)?;
        Some(named)
    }

    /// Names with a side for parts, where their twins' names are free too.
    fn sided(&self, parts: &HashSet<String>, side: Side) -> Option<Names> {
        let creature = self.creature();
        let is_free = |name: &str| {
            !creature.parts.iter().any(|part| part.name == name) && !self.carve.is_missing(name)
        };
        let mut named = Names::new();
        for part in parts {
            let name = match twin_name(part) {
                Some(twin) => is_free(&twin).then(|| part.clone())?,
                None => {
                    let stems = (2..).map(|i| format!("{part}_{i}"));
                    let mut stems = std::iter::once(part.clone()).chain(stems);
                    let ends = [side, side.other()].map(Side::ending);
                    let is_free = |stem: &String| {
                        let mut names = ends.iter().map(|end| format!("{stem}{end}"));
                        names.all(|name| is_free(&name))
                    };
                    stems.find(is_free)? + side.ending()
                }
            };
            named.insert(part.clone(), name);
        }
        Some(named)
    }

    /// Ties the copies as the parts they were made from are tied.
    fn copy_strings(&mut self, body: &Body, named: &Names, side: Side) -> Option<()> {
        let body = body.armature.as_ref()?;
        let is_new = |name: &str| {
            let part = name.split('.').next().unwrap_or_default();
            named.values().any(|name| name == part)
        };
        for tie in body.ties() {
            if !is_new(&tie.from) && !tie.to.iter().any(|to| is_new(to)) {
                continue;
            }
            if body.beats().iter().any(|beat| beat.name == tie.from) {
                // One heart beats for both sides.
                let to = names(&body.both_sides(&tie.to));
                self.edit_string(&tie.name, |block| {
                    Edit::set_property(block.node(), "to", to)
                })?;
                continue;
            }
            let Some(twin) = body.twin_tie(tie) else {
                continue;
            };
            let name = match Side::of(&tie.name) {
                Some(_) => tie.name.to_string(),
                None => {
                    self.sided(&HashSet::from([tie.name.to_string()]), side)?[&*tie.name].clone()
                }
            };
            self.edit_string(&tie.name, |block| Edit::rename(name_of(block)?, &name))?;
            self.also(|document| document.add_tie(&twin, None, Called::TwinOf(&name)))?;
        }
        Some(())
    }

    /// Fuses the copies with what the parts they were made from are fused with, and ties them
    /// to what those are tied to.
    fn copy_fuses(&mut self, body: &Body, named: &Names) -> Option<()> {
        let body = body.armature.as_ref()?;
        for [a, b] in body.fuses() {
            if [a, b]
                .iter()
                .any(|limb| named.values().any(|name| *name == ***limb))
                && let Some([a, b]) = body.twin_fuse([a, b])
            {
                self.also(|document| document.set_fused(&a, &b, true))
                    .then_some(())?;
            }
        }
        // What was tied to a limb in the middle is tied to both copies.
        for [a, b] in body.bonds() {
            if [a, b]
                .iter()
                .any(|limb| named.values().any(|name| *name == ***limb))
                && let Some([a, b]) = body.twin_fuse([a, b])
            {
                self.also(|document| document.set_bonded(&a, &b, true))
                    .then_some(())?;
            }
        }
        Some(())
    }

    /// Lets the copies do what the parts they were made from do in each expression.
    fn copy_expressions(&mut self, body: &Body, named: &Names) -> Option<()> {
        let body = body.armature.as_ref()?;
        let twin = |name: &str| {
            let part = name.split('.').next()?;
            let twin = named.values().find(|new| *new == part)?;
            Some(format!("{}{}", twin_name(twin)?, &name[part.len()..]).into())
        };
        for expression in body.expressions() {
            let more = expression.mirrored(twin);
            if more.openings.is_empty() && more.bends.is_empty() {
                continue;
            }
            let mut both = expression.clone();
            both.openings.extend(more.openings);
            both.bends.extend(more.bends);
            self.also(|document| document.set_expression(&both))
                .then_some(())?;
        }
        Some(())
    }

    fn edit_string(
        &mut self,
        name: &str,
        edit: impl FnOnce(Primitive<'_>) -> Option<Edit>,
    ) -> Option<()> {
        let edit = edit(own_block(self.tree(), &self.name, "string", name)?)?;
        let tree = self.tree().apply(vec![edit]).ok()?;
        self.set_tree(tree);
        Some(())
    }
}

/// A part with the limbs, plates and muscles that are on it.
fn on_part(body: &Body, part: &str) -> HashSet<String> {
    let part_of = |joint: &str| joint.split('.').next().unwrap_or_default().to_owned();
    let mut parts = HashSet::from([part.to_owned()]);
    // Limbs come after what they grow from.
    for point in &body.points {
        let host = point.parent.as_deref().map(part_of);
        if host.is_some_and(|host| parts.contains(&host)) {
            parts.insert(point.spline.clone());
        }
    }
    let plates = body.armature.iter().flat_map(|body| body.plates());
    for plate in plates
        .filter(|plate| parts.contains(&part_of(&plate.home)))
        .collect::<Vec<_>>()
    {
        parts.insert(plate.name.to_string());
    }
    let heads = body.armature.iter().flat_map(|body| body.heads());
    let heads = heads.filter(|head| parts.contains(&part_of(&head.home)));
    let heads: Vec<_> = heads.map(|head| head.name.to_string()).collect();
    parts.extend(heads);
    let eyes = body.armature.iter().flat_map(|body| body.eyes());
    let eyes = eyes.filter(|eye| parts.contains(&part_of(&eye.home)));
    let eyes: Vec<_> = eyes.map(|eye| eye.name.to_string()).collect();
    parts.extend(eyes);
    let sacs = body.armature.iter().flat_map(|body| body.sacs());
    let sacs = sacs.filter(|sac| parts.contains(&part_of(&sac.home)));
    let sacs: Vec<_> = sacs.map(|sac| sac.name.to_string()).collect();
    parts.extend(sacs);
    let tugs = body.armature.iter().flat_map(|body| body.tugs());
    let tugs = tugs.filter(|tug| parts.contains(&part_of(&tug.home)));
    let tugs: Vec<_> = tugs.map(|tug| tug.name.to_string()).collect();
    parts.extend(tugs);
    // A muscle to a limb that is on this side only has nothing to hold on to over there.
    let straps = body.armature.iter().flat_map(|armature| {
        let is_copied = |home: &str| parts.contains(&part_of(home));
        let straps = armature.straps().iter().filter(move |strap| {
            let mut homes = strap.ends.iter().map(|end| &end.home);
            homes.clone().any(|home| is_copied(home))
                && homes.all(|home| is_copied(home) || armature.twin(home).is_some())
        });
        straps.map(|strap| strap.name.to_string())
    });
    let straps: Vec<_> = straps.collect();
    parts.extend(straps);
    // The same goes for the skin between limbs.
    let webs = body.armature.iter().flat_map(|armature| {
        let is_copied = |home: &str| parts.contains(&part_of(home));
        let webs = armature.webs().iter().filter(move |web| {
            let mut homes = web.sides.iter().flatten().map(|spot| &spot.home);
            homes.clone().any(|home| is_copied(home))
                && homes.all(|home| is_copied(home) || armature.twin(home).is_some())
        });
        webs.map(|web| web.name.to_string())
    });
    let webs: Vec<_> = webs.collect();
    parts.extend(webs);
    parts
}

/// The file with new names for parts, and a twin below each of them.
fn with_copies(tree: &Tree, creature: &str, body: &Body, named: &Names) -> Option<Tree> {
    let armature = body.armature.as_ref()?;
    let view = creatures(tree).find(|c| c.name() == Some(creature))?;
    let sliders: Vec<_> = view.params().filter_map(|param| param.name()).collect();
    // What the copies are on instead.
    let twin_of = |part: &str| match named.get(part) {
        Some(name) => twin_name(name),
        None => {
            let limb = body.points.iter().find(|point| point.spline == part);
            let there = armature.twin(limb.map_or(part, |point| &point.joint))?;
            let there = there.split('.').next()?;
            (there != part).then(|| there.to_owned())
        }
    };
    let mut edits = Vec::new();
    let mut copied = 0;
    for block in view.primitives() {
        let mut mentions = vec![];
        for line in block.properties() {
            let property = line.target().map(Node::text).unwrap_or_default();
            if !NO_PARTS.contains(&&*property) {
                mentions.extend(line.value().into_iter().flat_map(parts_in));
            }
        }
        mentions.retain(|name| !sliders.contains(&name.text()));
        let own = block.name().filter(|name| named.contains_key(*name));
        if own.is_some() {
            mentions.push(name_of(block)?);
        }
        for name in &mentions {
            if let Some(new) = named.get(name.text()).filter(|new| *new != name.text()) {
                edits.push(Edit::rename(*name, new)?);
            }
        }
        if own.is_some() {
            let twins = mentions
                .iter()
                .filter_map(|name| Edit::rename(*name, &twin_of(name.text())?));
            let mut changes: Vec<_> = twins.collect();
            changes.extend(flips(block, body)?);
            edits.push(Edit::copy(block.node(), changes)?);
            copied += 1;
        }
    }
    for line in view.reactions() {
        for name in line.target().into_iter().flat_map(parts_in) {
            if let Some(new) = named.get(name.text()).filter(|new| *new != name.text()) {
                edits.push(Edit::rename(name, new)?);
            }
        }
    }
    for line in view.sliders().flat_map(|slider| slider.lines()) {
        let Some(Expr::Field { base, name }) = line.target().and_then(Node::expr) else {
            continue;
        };
        let Some(new) = named.get(&base.text()) else {
            continue;
        };
        let op = line.node().text();
        let op = op.get(line.target()?.text().len()..)?.trim_start();
        let op = op.get(..2)?;
        let value = super::sliders::mirrored_value(name, line)?;
        let twin = format!("{}.{name} {op} {value}", twin_name(new)?);
        edits.extend(
            parts_in(base)
                .first()
                .and_then(|name| Edit::rename(*name, new)),
        );
        edits.push(Edit::add_below(line.node(), &twin)?);
    }
    // Anything else comes from a base, or is in two pieces.
    (copied == named.len()).then(|| tree.apply(edits).ok())?
}

/// Where a block says what it is called.
pub(super) fn name_of(block: Primitive<'_>) -> Option<Token<'_>> {
    let mut names = block.node().tokens().filter(|t| t.kind() == Kind::Ident);
    names.find(|token| Some(token.text()) == block.name())
}

/// The names in a value that can stand for a part: not what comes after a dot.
pub(crate) fn parts_in(value: Node<'_>) -> Vec<Token<'_>> {
    let mut last = None;
    let tokens = value.all_tokens().filter(|token| !token.kind().is_trivia());
    let names = tokens.filter(|token| {
        let before = last.replace(token.kind());
        token.kind() == Kind::Ident && before != Some(Kind::Dot)
    });
    names.collect()
}

/// A number or a list of them with the sign the other way around.
pub(super) fn negated(value: Node<'_>) -> Option<String> {
    if let Some(Expr::List(items)) = value.expr() {
        let items = items.iter().map(|item| negated(*item));
        return Some(format!(
            "[{}]",
            items.collect::<Option<Vec<_>>>()?.join(", ")
        ));
    }
    let text = value.text();
    Some(match text.parse::<f64>() {
        // There is no zero below zero.
        Ok(number) => Num::from(0.0 - number).to_string(),
        Err(_) => format!("-({text})"),
    })
}

/// Puts the places in a block on the other side.
fn flips(block: Primitive<'_>, body: &Body) -> Option<Vec<Edit>> {
    let mut edits = Vec::new();
    for line in block.properties() {
        let property = line.target().map(Node::text).unwrap_or_default();
        if property == "turns" {
            let own = body.points.iter();
            let own = own.filter(|point| Some(&*point.spline) == block.name());
            let turns = own.map(|point| point.turning.mirrored());
            edits.push(Edit::replace(line.value()?, turns_text(turns))?);
            continue;
        }
        // The side of a bone points the other way there.
        if property == "bow_side" {
            let value = line.value()?;
            edits.push(Edit::replace(value, negated(value)?)?);
            continue;
        }
        // The skin of a head is the same on both sides.
        if property == "skin" && block.kind() != Some("head") {
            let skin = line.value()?;
            edits.push(Edit::replace(skin, mirrored_skin(skin)?)?);
            continue;
        }
        let places = if PLACES.contains(&&*property) {
            let Expr::List(places) = line.value()?.expr()? else {
                return None;
            };
            places
        } else if OFFSETS.contains(&&*property) {
            vec![line.value()?]
        } else {
            continue;
        };
        for place in places {
            let Expr::Tuple(numbers) = place.expr()? else {
                return None;
            };
            let x = numbers.first()?;
            let text = match x.expr()? {
                Expr::Number { value: 0.0, .. } => continue,
                Expr::Number { .. } | Expr::Name(_) => format!("-{}", x.text()),
                Expr::Neg(inner) if matches!(inner.expr(), Some(Expr::Number { .. })) => {
                    inner.text()
                }
                _ => format!("-({})", x.text()),
            };
            edits.push(Edit::replace(*x, text)?);
        }
    }
    Some(edits)
}

/// The skin of a limb as it is on the other side: each row starts at the front too, but
/// goes around the other way.
pub(super) fn mirrored_skin(skin: Node<'_>) -> Option<String> {
    let Expr::List(rows) = skin.expr()? else {
        return None;
    };
    let mut text = String::from("[");
    for row in rows {
        let Expr::List(numbers) = row.expr()? else {
            return None;
        };
        let (front, others) = numbers.split_first()?;
        let numbers = std::iter::once(front).chain(others.iter().rev());
        let numbers: Vec<_> = numbers.map(|number| number.text().to_string()).collect();
        text += &format!("\n        [{}],", numbers.join(", "));
    }
    Some(text + "\n      ]")
}

/// Whether nothing but the names changed, and each part with a new one has its twin.
fn is_copied(before: &Body, after: &Body, named: &Names) -> bool {
    let (Some(old), Some(new)) = (&before.armature, &after.armature) else {
        return false;
    };
    let is_near = |a: Vec3, b: Vec3| a.distance(b) < 1e-3;
    let limbs = before.points.iter().all(|point| {
        let find = |joint: &str| after.points.iter().find(|other| other.joint == joint);
        let is_same = |joint: &str, flip: bool| {
            find(joint).is_some_and(|other| {
                let place = if flip {
                    // Where it starts is as far off the middle as its host is.
                    is_near(
                        other.position - other.offset,
                        mirrored(point.position - point.offset),
                    )
                } else {
                    is_near(other.position, point.position)
                };
                let looks = (other.radius - point.radius).abs() < 1e-4
                    && (other.tone, other.crease, other.wring, other.muscle)
                        == (point.tone, point.crease, point.wring, point.muscle);
                place && looks
            })
        };
        match renamed(&point.joint, named) {
            Some(name) => {
                is_same(&name, false) && twin_name(&name).is_some_and(|twin| is_same(&twin, true))
            }
            None => is_same(&point.joint, false),
        }
    });
    let plates = old.plates().iter().all(|plate| {
        let find = |name: &str| new.plates().iter().find(|other| *other.name == *name);
        let home = renamed(&plate.home, named).unwrap_or(plate.home.to_string());
        let is_same = |name: &str, flip: bool| {
            find(name).is_some_and(|other| {
                let corners = plate.outline.iter().zip(&other.outline);
                let home = if flip {
                    new.twin(&home)
                } else {
                    Some(home.as_str().into())
                };
                home.is_some_and(|home| home == other.home)
                    && plate.outline.len() == other.outline.len()
                    && corners
                        .into_iter()
                        .all(|(a, b)| is_near(if flip { mirrored(*a) } else { *a }, *b))
            })
        };
        match named.get(&*plate.name) {
            Some(name) => {
                is_same(name, false) && twin_name(name).is_some_and(|twin| is_same(&twin, true))
            }
            None => is_same(&plate.name, false),
        }
    });
    let straps = old.straps().iter().all(|strap| {
        let find = |name: &str| new.straps().iter().find(|other| *other.name == *name);
        match named.get(&*strap.name) {
            Some(name) => find(name).is_some_and(|copy| {
                let there = twin_name(name).and_then(|twin| find(&twin).cloned());
                let ends = copy.twin(new).map(|twin| twin.ends);
                there.is_some_and(|there| {
                    ends.is_some_and(|ends| {
                        let mut ends = ends.iter().zip(&there.ends);
                        ends.all(|(a, b)| a.home == b.home && is_near(a.offset, b.offset))
                    })
                })
            }),
            None => find(&strap.name).is_some(),
        }
    });
    let webs = old.webs().iter().all(|web| {
        let find = |name: &str| new.webs().iter().find(|other| *other.name == *name);
        match named.get(&*web.name) {
            Some(name) => find(name).is_some_and(|copy| {
                let there = twin_name(name).and_then(|twin| find(&twin));
                let sides = copy.twin(new).map(|twin| twin.sides);
                there.is_some_and(|there| Some(&there.sides) == sides.as_ref())
            }),
            None => find(&web.name).is_some(),
        }
    });
    let joints = |body: &Armature| body.joints(&Default::default()).len();
    let is_known = |joint: JointId| renamed(old.name(joint), named).is_some();
    let copied = old.joints(&Default::default());
    let copied = copied.iter().filter(|(joint, _)| is_known(*joint)).count();
    limbs
        && plates
        && straps
        && webs
        && after.notices.len() == before.notices.len()
        && old.ties().len() == new.ties().len()
        && joints(new) == joints(old) + copied
}
