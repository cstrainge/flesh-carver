//! Doing the work that was put into one limb to another one, fitted to it.
//!
//! What a limb is stays as it is: where it grows, how long and how thick it is, how it bends
//! and how it is posed. What was made of it goes across: what its flesh is like, and the
//! claws, plates and muscles on it. Everything is looked at as a property or a part of the
//! file, so this knows nothing about any kind of tool.

use std::collections::HashSet;

use flesh_kernel::{
    Armature, CrossSection, Field, Mat3, Quat, Scar, Side, TaperedCapsule, Vec3, mirrored,
    twin_name,
};

use super::across::{OFFSETS, PLACES};
use super::grafts::{carried, count, host_of, limbs, stem};
use super::{Document, NO_PARTS, parts_in, tuple, turns_text};
use crate::body::{Body, Properties, is_limb, parent_place, position, properties};
use crate::graft::{Fit, Meaning, Names, all_on, fitted, meaning, mentions, written};
use crate::layers::Part;
use crate::reshape::{on_each_bone, spread};
use crate::value::Value;
use flesh_syntax::ast::AssignOp;

/// What a limb is, and not what was made of it.
const ITS_OWN: [&str; 10] = [
    "parent",
    "points",
    "radius",
    "front",
    "turns",
    "glide",
    "secondary",
    "export",
    "edit",
    "material",
];
/// Lists with a number for each point of the limb.
const FOR_POINTS: [&str; 14] = [
    "bow",
    "bow_side",
    "core",
    "core_aspect",
    "aspect",
    "pinch",
    "flatten",
    "tone",
    "crease",
    "wring",
    "loose",
    "fat",
    "solid",
    "softness",
];

/// What one limb gets from another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Work {
    /// Properties of parts that are there: the part, the property and its value.
    pub lines: Vec<[String; 3]>,
    pub parts: Vec<NewPart>,
    /// The limb that the work was put into and the ones that hang on it, each with the one
    /// that gets its work.
    pub limbs: Vec<[String; 2]>,
    /// The parts that were copied, each with its copy and how much bigger that is.
    pub copies: Vec<([String; 2], f32)>,
    /// Whether left and right change places.
    pub is_flipped: bool,
}

/// A part as it goes into the file.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPart {
    pub kind: String,
    pub name: String,
    pub lines: Vec<[String; 2]>,
}

impl Work {
    /// What was carved into a copied part, such as a plate or a claw, on the copy. `flesh` is
    /// the body with the copy, at rest. `None` if it was not on a part that was copied.
    ///
    /// For a stroke on the bones inside, `flesh` is those bones, and it goes to the limbs too.
    pub fn carry(&self, scar: &Scar, flesh: &Field) -> Option<Scar> {
        let holder = &scar.points().first()?.first()?.bone;
        let part = &holder[..holder.find(['.', '/']).unwrap_or(holder.len())];
        let copies = self.copies.iter().map(|(both, _)| both);
        let mut size = self.copies.iter().find(|([own, _], _)| own == part);
        let own_size;
        let limbs = self.limbs.iter().filter(|_| scar.is_in_bone());
        if let Some(both) = limbs.clone().find(|[own, _]| own == part) {
            let there = format!("{}{}", both[1], &holder[part.len()..]);
            let thick = |bone: &str| Some(flesh.part(bone)?.rest.radii().iter().sum::<f32>());
            own_size = (both.clone(), thick(&there)? / thick(holder)?.max(1e-6));
            size = Some(&own_size);
        }
        let names = copies.chain(limbs);
        let names = names.map(|[own, there]| (own.clone(), there.clone()));
        let scar = carried(scar, &names.collect(), size?.1, flesh)?;
        // The other limb may have fewer bones.
        let is_there = |bone: &str| flesh.part(bone).is_some() || flesh.plate(bone).is_some();
        let mut anchors = scar.points().iter().flatten();
        if scar.is_in_bone() && !anchors.all(|anchor| is_there(&anchor.bone)) {
            return None;
        }
        if !self.is_flipped {
            return Some(scar);
        }
        let hair = scar
            .hair()
            .map(|hair| hair.iter().copied().map(mirrored).collect());
        let scar = scar.rehung(|anchor| {
            let mut anchor = anchor.clone();
            anchor.coords.direction = mirrored(anchor.coords.direction);
            Some(anchor)
        })?;
        let row = scar.row().map(|row| row.each(|quill| quill.each(mirrored)));
        let scar = row.map_or(scar.clone(), |row| scar.with_row(row));
        Some(hair.map_or(scar.clone(), |hair| scar.with_hair(hair)))
    }
}

/// The body that both limbs are on.
struct Table<'a> {
    body: &'a Body,
    armature: &'a Armature,
}

/// A place on a limb, counted in its points.
type Place<'a> = (&'a str, f64);

impl Table<'_> {
    fn points(&self, limb: &str) -> Vec<(Vec3, f32)> {
        let points = self.body.points.iter().filter(|point| point.spline == limb);
        points.map(|point| (point.position, point.radius)).collect()
    }

    /// How far along each point is, from 0 to 1.
    fn stops(&self, limb: &str) -> Vec<f64> {
        let mut stops = vec![0.0];
        for ends in self.points(limb).windows(2) {
            stops.push(stops[stops.len() - 1] + f64::from(ends[0].0.distance(ends[1].0)));
        }
        let long = stops[stops.len() - 1].max(1e-9);
        stops.iter().map(|stop| stop / long).collect()
    }

    /// The same place on another limb. Joint for joint if it has as many, and otherwise as
    /// far along it.
    fn across(&self, (from, at): Place<'_>, to: &str) -> f64 {
        let [own, other] = [from, to].map(|limb| self.stops(limb));
        if own.len() == other.len() {
            return at;
        }
        let part = |stops: &[f64], at: f64| {
            let i = (at.max(0.0) as usize).min(stops.len().saturating_sub(2));
            let next = stops.get(i + 1).unwrap_or(&stops[i]);
            stops[i] + (next - stops[i]) * (at - i as f64)
        };
        let along = part(&own, at);
        let next = other.iter().position(|stop| along <= *stop);
        match next.unwrap_or(other.len() - 1) {
            0 => 0.0,
            i => i as f64 - 1.0 + (along - other[i - 1]) / (other[i] - other[i - 1]).max(1e-9),
        }
    }

    /// How thick a limb is there.
    fn thick(&self, (limb, at): Place<'_>) -> Option<f32> {
        let points = self.points(limb);
        let i = (at.max(0.0) as usize).min(points.len().checked_sub(1)?);
        let next = points.get(i + 1).unwrap_or(&points[i]);
        let t = (at as f32 - i as f32).clamp(0.0, 1.0);
        Some((points[i].1 + (next.1 - points[i].1) * t).max(1e-6))
    }

    /// Which way the bone there faces: sideways, along it and out of its front.
    fn frame(&self, (limb, at): Place<'_>) -> Option<Mat3> {
        let joint = |i: f64| self.armature.find(&format!("{limb}.{i}"));
        let end = joint(at.ceil().max(1.0)).or_else(|| joint(at.floor()))?;
        let start = self.armature.parent_of(end)?;
        let [a, b] = [start, end].map(|joint| self.armature.joint_at_rest(joint).position);
        let front = self.armature.bone(end)?.front;
        let round = [CrossSection::default(); 2];
        let bone = TaperedCapsule::new(a, b, 1.0, 1.0, front, round);
        let [side, axis, front] = bone.frame();
        Some(Mat3::from_cols(side, axis, front))
    }

    /// How a part that is at one place is turned and scaled to be at the other.
    fn fit(&self, from: Place<'_>, to: Place<'_>, is_flipped: bool) -> Option<Fit> {
        let own = self.frame(from)?;
        let own = if is_flipped {
            // The other way around, so that it is still a turn after the mirror.
            let [side, axis, front] = [own.x_axis, own.y_axis, own.z_axis].map(mirrored);
            Mat3::from_cols(-side, axis, front)
        } else {
            own
        };
        Some(Fit {
            turn: Quat::from_mat3(&(self.frame(to)? * own.transpose())).normalize(),
            size: self.thick(to)? / self.thick(from)?,
        })
    }

    /// The limbs right on this one, from its start to its end.
    fn hung(&self, limb: &str) -> Vec<String> {
        let on = |other: &String| host_of(self.armature, other).as_deref() == Some(limb);
        limbs(self.armature).into_iter().filter(on).collect()
    }

    /// Each limb of one tree with its counterpart in the other. Those that have none are
    /// left out, with all that is on them.
    fn pairs(&self, document: &Document, from: &str, to: &str) -> Vec<[String; 2]> {
        let mut pairs = vec![[from.to_owned(), to.to_owned()]];
        let mut next = 0;
        while let Some([from, to]) = pairs.get(next).cloned() {
            next += 1;
            let mut free = self.hung(&to);
            free.retain(|limb| *limb != from);
            let mut lone = Vec::new();
            for limb in self.hung(&from).into_iter().filter(|limb| *limb != to) {
                let at = document.seat_of(&limb).unwrap_or(0.0);
                let at = self.across((&from, at), &to);
                let far = |other: &String| (document.seat_of(other).unwrap_or(0.0) - at).abs();
                let alike = free.iter().enumerate();
                let alike = alike.filter(|(_, other)| stem(other) == stem(&limb));
                let nearest = alike.min_by(|a, b| far(a.1).total_cmp(&far(b.1)));
                match nearest {
                    Some((i, _)) => pairs.push([limb, free.remove(i)]),
                    None => lone.push(limb),
                }
            }
            // Others can have names of their own, such as the claws of an index and a thumb.
            let is_solid = |limb: &str| {
                let end = self.armature.find(&format!("{limb}.1"));
                let bone = end.and_then(|end| self.armature.bone(end));
                bone.is_some_and(|bone| bone.solid >= 0.5)
            };
            for limb in lone {
                let kind = |limb: &str| (count(self.armature, limb), is_solid(limb));
                let alike = free.iter().position(|other| kind(other) == kind(&limb));
                pairs.extend(alike.map(|i| [limb, free.remove(i)]));
            }
        }
        pairs
    }
}

/// A value on the other side of the body.
fn flipped(value: &Value, property: &str) -> Value {
    let flip = |place: &Value| match place {
        Value::List(numbers) => {
            let mut numbers = numbers.clone();
            if let Some(Value::Number(x)) = numbers.first_mut() {
                *x = -*x;
            }
            Value::List(numbers)
        }
        other => other.clone(),
    };
    match value {
        _ if OFFSETS.contains(&property) => flip(value),
        Value::List(places) if PLACES.contains(&property) => {
            Value::List(places.iter().map(flip).collect())
        }
        // The same bow leans to the other side there.
        Value::Number(side) if property == "bow_side" => Value::Number(-*side),
        Value::List(sides) if property == "bow_side" => {
            Value::List(sides.iter().map(|side| flipped(side, property)).collect())
        }
        // Each row starts at the front, and goes around the other way.
        Value::List(rows) if property == "skin" => {
            let rows = rows.iter().map(|row| match row {
                Value::List(row) if !row.is_empty() => {
                    let others = row[1..].iter().rev();
                    Value::List(row[..1].iter().chain(others).cloned().collect())
                }
                other => other.clone(),
            });
            Value::List(rows.collect())
        }
        other => other.clone(),
    }
}

/// The places that a part holds on to.
fn ends_of(values: &Properties<'_>) -> [Option<String>; 3] {
    ["parent", "from", "to"].map(|end| match values.get(end) {
        Some(Value::Path(path)) => Some(path.clone()),
        _ => None,
    })
}

/// How far apart two places on a limb can be, in points, for what is there to be the same part.
const SAME_PLACE: f64 = 0.3;

/// The limb and the place in a value such as `arm.points[0.3]`.
fn place_in(path: &str) -> (&str, &str) {
    path.split_at(path.find('.').unwrap_or(path.len()))
}

/// How a value gets to the other limb.
struct Way<'a> {
    table: &'a Table<'a>,
    /// What everything is called there.
    names: &'a Names,
    /// Where both limbs leave the body.
    seats: [Place<'a>; 2],
    is_flipped: bool,
}

impl Way<'_> {
    /// The same place on what belongs to the other limb. `None` if nothing there does.
    fn across(&self, path: &str) -> Option<String> {
        let (limb, rest) = place_in(path);
        let count = self.table.points(limb).len();
        let at = (!rest.is_empty())
            .then(|| parent_place(path, count))
            .flatten();
        let written = |limb: &str, at: f64| {
            format!(
                "{limb}.points[{}]",
                flesh_syntax::Num::from((at * 1e4).round() / 1e4)
            )
        };
        if let Some(there) = self.names.get(limb) {
            // One that is new has the points of the one it was made from.
            let is_there = !self.table.points(there).is_empty();
            return Some(match at {
                Some(at) if is_there => written(there, self.table.across((limb, at), there)),
                _ => format!("{there}{rest}"),
            });
        }
        // What also holds on to the body does so as far from the other limb.
        let [(own, from), (host, to)] = self.seats;
        if limb != own {
            return None;
        }
        let last = self.table.points(host).len().checked_sub(1)? as f64;
        Some(written(host, (at? - from + to).clamp(0.0, last)))
    }

    /// Whether a part that holds on to `there` is where the copy of one on `ends` would be,
    /// such as one from the last time.
    fn is_same_place(&self, ends: &[Option<String>; 3], there: &[Option<String>; 3]) -> bool {
        let mut both = ends.iter().zip(there);
        let is_near = |end: &str, there: &str| {
            let end = self.across(end)?;
            let place = |path: &str| {
                let (limb, _) = place_in(path);
                parent_place(path, self.table.points(limb).len())
            };
            let far = (place(&end)? - place(there)?).abs();
            Some(place_in(&end).0 == place_in(there).0 && far < SAME_PLACE)
        };
        ends.iter().any(Option::is_some)
            && both.all(|both| match both {
                (Some(end), Some(there)) => is_near(end, there).unwrap_or(false),
                (None, None) => true,
                _ => false,
            })
    }

    fn renamed(&self, value: &Value) -> Option<Value> {
        Some(match value {
            Value::Path(path) => Value::Path(self.across(path)?),
            Value::List(all) => Value::List(
                all.iter()
                    .map(|value| self.renamed(value))
                    .collect::<Option<_>>()?,
            ),
            other => other.clone(),
        })
    }

    /// How a part fits there, by the first place that it holds on to.
    fn fit_at(&self, path: &str) -> Option<Fit> {
        let (limb, _) = place_in(path);
        let at = parent_place(path, self.table.points(limb).len())?;
        let there = self.across(path)?;
        let (other, _) = place_in(&there);
        let count = self.table.points(other).len();
        // It is on something that comes along, and goes where that goes.
        if count == 0 {
            return None;
        }
        let to = parent_place(&there, count)?;
        self.table.fit((limb, at), (other, to), self.is_flipped)
    }

    /// The value of a property there.
    fn line(&self, kind: &str, property: &str, value: &Value, fit: Fit) -> Option<String> {
        let value = if self.is_flipped {
            flipped(value, property)
        } else {
            value.clone()
        };
        let value = fitted(&value, kind, property, meaning(kind, property), fit);
        let value = if NO_PARTS.contains(&property) {
            value
        } else {
            self.renamed(&value)?
        };
        if let ("skin", Value::List(rows)) = (property, &value)
            && kind != "head"
        {
            let rows = rows
                .iter()
                .map(|row| format!("\n        {},", written(row)));
            return Some(format!("[{}\n      ]", rows.collect::<String>()));
        }
        Some(match position(&value) {
            Some(place) if OFFSETS.contains(&property) || property == "slide" => tuple(place),
            _ => written(&value),
        })
    }
}

/// A line as the artist wrote it, if it means the same on the other limb.
fn as_written(part: &Part<'_>, property: &str, is_flipped: bool) -> Option<String> {
    let line = part.properties.iter().find(|line| line.name == property)?;
    let [(AssignOp::Set, value)] = line.steps[..] else {
        return None;
    };
    let is_sided = OFFSETS.contains(&property)
        || PLACES.contains(&property)
        || ["skin", "bow_side"].contains(&property);
    let is_same = meaning(part.kind, property) == Meaning::Same && !(is_flipped && is_sided);
    let names_none = NO_PARTS.contains(&property) || parts_in(value.node).is_empty();
    (is_same && names_none && property != "turns").then(|| value.node.text())
}

impl Document {
    /// What another limb would get to be made like `from`, with all that is on both. `twin`
    /// is the same for the limb across from it, if that gets it too, so that what is new on
    /// them belongs together. `None` if one of them is not there, or one is on the other.
    pub fn work_for(&self, from: &str, onto: &str, twin: Option<&Work>) -> Option<Work> {
        let body = self.build();
        let armature = body.armature.as_ref()?;
        let table = Table {
            body: &body,
            armature,
        };
        if from == onto || table.points(from).is_empty() || table.points(onto).is_empty() {
            return None;
        }
        let creature = self.creature();
        let sliders = creature.slider_values(&mut Vec::new());
        let part = |name: &str| creature.parts.iter().find(|part| part.name == name);
        let pairs = table.pairs(self, from, onto);
        let is_flipped = match twin {
            Some(twin) => !twin.is_flipped,
            None => matches!([from, onto].map(Side::of), [Some(a), Some(b)] if a != b),
        };

        // Everything on the limb, and what also holds on to the body.
        let first = part(from)?.name;
        let own = all_on(&creature, HashSet::from([first]));
        if own.contains(onto) {
            return None;
        }
        let hosts = [from, onto].map(|limb| host_of(armature, limb));
        let seats = [from, onto].map(|limb| self.seat_of(limb).unwrap_or(0.0));
        let seats = [0, 1].map(|i| (hosts[i].as_deref().unwrap_or_default(), seats[i]));
        let reaches = |part: &&Part<'_>| {
            let named = mentions(&creature, part);
            part.kind == "muscle"
                && named.iter().any(|name| own.contains(name))
                && !hosts[1].as_deref().is_none_or(str::is_empty)
                && named
                    .iter()
                    .all(|name| own.contains(name) || *name == seats[0].0)
        };
        let is_matched = |name: &str| pairs.iter().any(|[own, _]| own == name);
        let new = creature
            .parts
            .iter()
            .filter(|part| !is_matched(part.name) && (own.contains(part.name) || reaches(part)));
        let new: Vec<_> = new.collect();

        let mut names: Names = pairs
            .iter()
            .map(|[own, there]| (own.clone(), there.clone()))
            .collect();
        match twin {
            Some(twin) => {
                for (part, ([_, there], _)) in new.iter().zip(&twin.copies) {
                    names.insert(part.name.into(), twin_name(there)?);
                }
            }
            None => {
                let has_twin = twin_name(onto).is_some_and(|twin| part(&twin).is_some());
                let way = Way {
                    table: &table,
                    names: &names,
                    seats,
                    is_flipped,
                };
                let mut had = Names::new();
                for new in &new {
                    let there = creature.parts.iter().filter(|old| {
                        !had.values().any(|name| name == old.name)
                            && !own.contains(old.name)
                            && (!has_twin || twin_name(old.name).is_some())
                    });
                    let ends = ends_of(&properties(new, &sliders, &mut Vec::new()));
                    let mut there = there.filter(|old| {
                        let old_ends = || ends_of(&properties(old, &sliders, &mut Vec::new()));
                        old.kind == new.kind
                            && !is_limb(new.kind)
                            && stem(old.name) == stem(new.name)
                            && way.is_same_place(&ends, &old_ends())
                    });
                    if let Some(old) = there.next() {
                        had.insert(new.name.into(), old.name.into());
                    }
                }
                let side = Side::of(onto).filter(|_| has_twin);
                let fresh = new.iter().map(|part| part.name);
                let fresh = fresh.filter(|name| !had.contains_key(*name));
                names.extend(self.graft_names(fresh, side, None)?);
                names.extend(had);
            }
        }
        let way = Way {
            table: &table,
            names: &names,
            seats,
            is_flipped,
        };

        let mut work = Work {
            limbs: pairs.clone(),
            is_flipped,
            ..Work::default()
        };
        for [own, there] in &pairs {
            let (own, other) = (part(own)?, part(there)?);
            let [count, count_there] = [own.name, there].map(|limb| table.points(limb).len());
            let fit = table.fit((own.name, 0.5), (there, 0.5), is_flipped)?;
            let mean = |limb: &str| {
                let points = table.points(limb);
                points.iter().map(|point| point.1).sum::<f32>() / points.len() as f32
            };
            let fit = Fit {
                size: mean(there) / mean(own.name).max(1e-6),
                ..fit
            };
            let values = properties(own, &sliders, &mut Vec::new());
            for line in &own.properties {
                let property = line.name;
                let is_other_kind = on_each_bone(property).is_some() && own.kind != other.kind;
                if ITS_OWN.contains(&property) || is_other_kind {
                    continue;
                }
                let Some(value) = values.get(property) else {
                    continue;
                };
                let text = if count == count_there {
                    as_written(own, property, is_flipped)
                } else {
                    None
                };
                let text = text.or_else(|| {
                    let value = match value {
                        Value::List(_)
                            if count != count_there && FOR_POINTS.contains(&property) =>
                        {
                            spread(value, count_there)?
                        }
                        Value::List(sizes)
                            if count != count_there && on_each_bone(property).is_some() =>
                        {
                            let usual = on_each_bone(property)?;
                            let bones = count_there.checked_sub(1)?;
                            let size = |bone: usize| {
                                let at = table.across((there, bone as f64 + 0.5), own.name);
                                sizes
                                    .get(at as usize)
                                    .cloned()
                                    .unwrap_or(Value::Number(usual))
                            };
                            Value::List((0..bones).map(size).collect())
                        }
                        value => value.clone(),
                    };
                    way.line(own.kind, property, &value, fit)
                });
                if let Some(text) = text {
                    work.lines.push([there.clone(), property.to_owned(), text]);
                }
            }
        }

        // Limbs come after what they grow from, so what a part is on has its fit already.
        let mut fits: Vec<(&str, Fit)> = Vec::new();
        for part in new {
            let values = properties(part, &sliders, &mut Vec::new());
            let ends = ends_of(&values);
            let ends = ends.each_ref().map(Option::as_deref);
            let fit_of = |path: &str| {
                let host = place_in(path).0;
                let known = fits.iter().find(|(name, _)| *name == host);
                known.map(|(_, fit)| *fit).or_else(|| way.fit_at(path))
            };
            let on_limb = |path: &&str| names.contains_key(place_in(path).0);
            let held = ends.iter().flatten().find(|path| on_limb(path));
            let fit = held.and_then(|path| fit_of(path)).unwrap_or(Fit {
                size: table.thick((onto, 0.5))? / table.thick((from, 0.5))?,
                ..Fit::default()
            });
            let mut lines = Vec::new();
            for line in &part.properties {
                let property = line.name;
                if property == "turns" {
                    let points = body.points.iter().filter(|point| point.spline == part.name);
                    let turns = points.map(|point| match is_flipped {
                        true => point.turning.mirrored(),
                        false => point.turning,
                    });
                    lines.push([property.to_owned(), turns_text(turns)]);
                    continue;
                }
                let Some(value) = values.get(property) else {
                    continue;
                };
                // The end of a muscle on the body goes by how thick the body is.
                let fit = match property {
                    "from_offset" | "from_offsets" => ends[1].and_then(fit_of).unwrap_or(fit),
                    "to_offset" | "to_offsets" => ends[2].and_then(fit_of).unwrap_or(fit),
                    _ => fit,
                };
                let text = as_written(part, property, is_flipped);
                let text = text.or_else(|| way.line(part.kind, property, value, fit))?;
                lines.push([property.to_owned(), text]);
            }
            if is_limb(part.kind) && !values.contains_key("front") {
                // What is straight ahead for one limb may not be that for the other.
                lines.push(["front".to_owned(), tuple(fit.turn * Vec3::Z)]);
            }
            fits.push((part.name, fit));
            let both = [part.name.to_owned(), names[part.name].clone()];
            work.copies.push((both, fit.size));
            let name = names[part.name].clone();
            if creature.parts.iter().any(|old| old.name == name) {
                let lines = lines.into_iter();
                let lines = lines.map(|[property, text]| [name.clone(), property, text]);
                work.lines.extend(lines);
                continue;
            }
            work.parts.push(NewPart {
                kind: part.kind.to_owned(),
                name,
                lines,
            });
        }
        Some(work)
    }

    /// Makes other limbs like `from`: they get what was made of it, with all that is on it,
    /// each fitted to its own size. With `mirrors`, the limbs across from them get it too.
    /// Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns what each limb got, or `None` and leaves the creature as it was if this file
    /// cannot do that.
    pub fn duplicate(&mut self, from: &str, onto: &[&str], mirrors: bool) -> Option<Vec<Work>> {
        self.cancel();
        let drag = self.start("");
        let done = self.try_duplicating(from, onto, mirrors);
        if done.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        done
    }

    fn try_duplicating(&mut self, from: &str, onto: &[&str], mirrors: bool) -> Option<Vec<Work>> {
        let body = self.build().armature?;
        let twin = |limb: &str| {
            let twin = twin_name(limb).filter(|_| mirrors)?;
            body.find(&format!("{twin}.0")).map(|_| twin)
        };
        let mut done = Vec::new();
        let mut had = HashSet::from([from.to_owned()]);
        had.extend(twin(from));
        for limb in onto {
            let twin = twin(limb);
            // The one on the same side comes first. The other gets it mirrored.
            let is_across = Side::of(from).is_some_and(|side| Side::of(limb) != Some(side));
            let [limb, twin] = match twin {
                Some(twin) if is_across => [twin, (*limb).to_owned()].map(Some),
                twin => [Some((*limb).to_owned()), twin],
            };
            let limb = limb?;
            if had.contains(&limb) {
                continue;
            }
            let work = self.work_for(from, &limb, None)?;
            let across = match &twin {
                Some(twin) => Some(self.work_for(from, twin, Some(&work))?),
                None => None,
            };
            had.insert(limb);
            had.extend(twin);
            for work in std::iter::once(work).chain(across) {
                self.take_work(&work)?;
                done.push(work);
            }
        }
        (!done.is_empty()).then_some(done)
    }

    /// Writes down what a limb got.
    pub(super) fn take_work(&mut self, work: &Work) -> Option<()> {
        for part in &work.parts {
            let lines = part.lines.iter();
            let lines: Vec<_> = lines.map(|[name, text]| (&**name, text.clone())).collect();
            self.add_block(&part.kind, &part.name, &lines)?;
        }
        for [limb, property, text] in &work.lines {
            let creature = self.creature();
            let kind = creature
                .parts
                .iter()
                .find(|part| part.name == limb)?
                .kind
                .to_owned();
            self.write_lines(&kind, limb, Some(vec![(&**property, text.clone())]))
                .then_some(())?;
        }
        let built = self.build();
        built.armature?.compile().ok()?;
        built.notices.is_empty().then_some(())
    }
}
