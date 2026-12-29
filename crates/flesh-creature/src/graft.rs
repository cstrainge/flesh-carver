//! Copying parts from one creature to another: ready-made pieces going onto a body, and
//! parts of a body being kept as a piece.
//!
//! A piece is a creature. Its first limb stands for the body and is never copied. Everything
//! else is, by what its properties are, and not by what kind of part it is.

use std::collections::{HashMap, HashSet};

use flesh_kernel::{Quat, Scar, Vec3};
use flesh_syntax::Num;
use flesh_syntax::ast::AssignOp;

use crate::body::{is_limb, place, position, properties};
use crate::document::{NO_PARTS, parts_in, tuple};
use crate::layers::{Creature, Part};
use crate::value::Value;

/// Old names of parts, with their new ones.
pub(crate) type Names = HashMap<String, String>;

/// What a property means to a part that gets another size or faces another way. Those that
/// are not here stay as they are.
pub(crate) fn meaning(kind: &str, property: &str) -> Meaning {
    match (kind, property) {
        (_, "points") => Meaning::Places,
        (_, "front" | "up" | "hook") => Meaning::Way,
        // The rest of a head is relative to its bone.
        ("head", _) => Meaning::Same,
        ("eye", "size") | ("muscle", "shape") => Meaning::Length,
        // These are in the directions of the bone that they are on.
        (_, "outline" | "from_offset" | "to_offset" | "slide") => Meaning::Length,
        (_, "from_offsets" | "to_offsets" | "edge") => Meaning::Length,
        (_, "radius" | "softness" | "thickness" | "glide") => Meaning::Length,
        _ => Meaning::Same,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Meaning {
    Same,
    /// Lengths, or places from a bone in that bone's own directions.
    Length,
    /// Places in the directions of the world.
    Places,
    /// A direction in the world.
    Way,
}

/// How a piece is put on a body.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub turn: Quat,
    pub size: f32,
}

impl Default for Fit {
    fn default() -> Self {
        Self {
            turn: Quat::IDENTITY,
            size: 1.0,
        }
    }
}

/// The shortest turn from one way to the other. Halfway around it goes over the top, so
/// that what is symmetric stays so.
pub fn arc(from: Vec3, to: Vec3) -> Quat {
    if from.dot(to) > -0.9999 {
        return Quat::from_rotation_arc(from, to);
    }
    let axis = if from.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let axis = axis.reject_from_normalized(from).normalize();
    Quat::from_axis_angle(axis, std::f32::consts::PI)
}

/// Parts that can be put on any body.
#[derive(Debug)]
pub struct Piece {
    pub(crate) blocks: Vec<Block>,
    /// From where it leaves the body to the end of its first limb.
    pub arm: Vec3,
    /// How thick its first limb is where it starts.
    pub thick: f32,
    /// What was sculpted into it.
    pub(crate) strokes: Vec<Vec<Scar>>,
}

/// A part that is ready to be written into another file.
#[derive(Debug)]
pub(crate) struct Block {
    pub kind: String,
    pub name: String,
    /// For a limb that is on the body itself, how far from the first one it is.
    pub hangs: Option<Vec3>,
    lines: Vec<(String, Line)>,
}

#[derive(Debug)]
enum Line {
    /// As it was written.
    Text(String),
    Value(Value, Meaning),
}

impl Block {
    pub fn has(&self, property: &str) -> bool {
        self.lines.iter().any(|(name, _)| name == property)
    }

    /// Its properties for another body. The parent of one that is on the body itself is
    /// left out, and so are its `points`: they are returned from where the piece starts.
    pub fn lines(&self, names: &Names, fit: Fit) -> (Vec<(&str, String)>, Vec<Vec3>) {
        let mut lines = Vec::new();
        let mut points = Vec::new();
        for (property, line) in &self.lines {
            let text = match (line, self.hangs) {
                (_, Some(_)) if property == "parent" => continue,
                (Line::Value(value, Meaning::Places), Some(start)) => {
                    let Value::List(places) = value else { continue };
                    let places = places.iter().filter_map(position);
                    points = places.map(|p| fit.turn * (start + p) * fit.size).collect();
                    continue;
                }
                (Line::Text(text), _) if NO_PARTS.contains(&&**property) => text.clone(),
                (Line::Text(text), _) => renamed_text(text, names),
                (Line::Value(value, meaning), _) => {
                    let value = fitted(value, &self.kind, property, *meaning, fit);
                    let is_place = matches!(&**property, "from_offset" | "to_offset" | "slide");
                    match position(&value) {
                        Some(p) if is_place || *meaning == Meaning::Way => tuple(p),
                        _ => renamed_text(&written(&value), names),
                    }
                }
            };
            lines.push((&**property, text));
        }
        (lines, points)
    }
}

impl Piece {
    pub(crate) fn read(creature: &Creature<'_>) -> Result<Self, String> {
        let mut limbs = creature.parts.iter().filter(|part| is_limb(part.kind));
        let body = limbs.next().ok_or("nothing in it has points")?;
        let built = creature.build();
        if let Some(notice) = built.notices.first() {
            return Err(notice.to_string());
        }
        let first = limbs
            .find(|part| {
                let mut points = built.points.iter();
                points.any(|point| point.spline == part.name && is_on(point, body.name))
            })
            .ok_or_else(|| format!("no limb grows out of `{}`", body.name))?;
        let of = |limb: &str| {
            let points = built.points.iter().filter(|point| point.spline == limb);
            points.collect::<Vec<_>>()
        };
        let points = of(first.name);
        let (Some(start), Some(end)) = (points.first(), points.last()) else {
            return Err(format!("`{}` has no points", first.name));
        };
        let root = start.offset;
        let arm = end.position - root;
        if arm.length() < 1e-4 {
            return Err(format!("`{}` has no length", first.name));
        }
        let hangs = |part: &Part<'_>| {
            let start = of(part.name).first().copied()?;
            is_on(start, body.name).then_some(start.offset - root)
        };
        let seeds = creature.parts.iter().filter(|part| is_limb(part.kind));
        let seeds = seeds.filter(|part| hangs(part).is_some());
        let copied = all_on(creature, seeds.map(|part| part.name).collect());
        let thick = start.radius;
        let blocks = blocks(creature, &copied, hangs);
        Ok(Self {
            blocks,
            arm,
            thick,
            strokes: Vec::new(),
        })
    }
}

fn is_on(point: &crate::Handle, limb: &str) -> bool {
    let host = point.parent.as_deref().and_then(place);
    host.is_some_and(|(host, _)| host == limb)
}

/// The parts that a part's properties name.
pub(crate) fn mentions<'a>(creature: &Creature<'a>, part: &Part<'a>) -> HashSet<&'a str> {
    let lines = part.properties.iter();
    let lines = lines.filter(|line| !NO_PARTS.contains(&line.name));
    let values = lines.flat_map(|line| line.steps.iter().map(|(_, value)| value.node));
    let named: HashSet<_> = values.flat_map(parts_in).map(|name| name.text()).collect();
    let all = creature.parts.iter().map(|part| part.name);
    all.filter(|name| named.contains(name)).collect()
}

/// Some parts with everything that holds on to them and to nothing else.
pub(crate) fn all_on<'a>(creature: &Creature<'a>, parts: HashSet<&'a str>) -> HashSet<&'a str> {
    let mut found = parts;
    let named: Vec<_> = creature
        .parts
        .iter()
        .map(|part| mentions(creature, part))
        .collect();
    // A beat, for one, is nowhere on the body. It comes with what listens to it.
    let mut loose = HashSet::new();
    for (part, named) in creature.parts.iter().zip(&named) {
        if !is_limb(part.kind) && named.is_empty() {
            loose.insert(part.name);
        }
    }
    loop {
        let before = found.len();
        for (part, named) in creature.parts.iter().zip(&named) {
            let is_held = named
                .iter()
                .any(|name| found.contains(name) && !loose.contains(name));
            let has_all = named
                .iter()
                .all(|name| found.contains(name) || loose.contains(name));
            if is_held && has_all {
                found.insert(part.name);
                found.extend(named);
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// Parts of a creature, ready for another one. `hangs` tells how far from where the first
/// limb leaves the body another one does, and nothing for what is on other parts.
pub(crate) fn blocks(
    creature: &Creature<'_>,
    parts: &HashSet<&str>,
    hangs: impl Fn(&Part<'_>) -> Option<Vec3>,
) -> Vec<Block> {
    let mut notices = Vec::new();
    let sliders = creature.slider_values(&mut notices);
    let parts = creature
        .parts
        .iter()
        .filter(|part| parts.contains(part.name));
    let blocks = parts.map(|part| {
        let values = properties(part, &sliders, &mut notices);
        let lines = part.properties.iter().filter_map(|property| {
            let meaning = meaning(part.kind, property.name);
            let line = match &property.steps[..] {
                // A formula would miss its sliders in another creature.
                [(AssignOp::Set, value)]
                    if meaning == Meaning::Same
                        && parts_in(value.node)
                            .iter()
                            .all(|name| !sliders.contains_key(name.text())) =>
                {
                    Line::Text(value.node.text())
                }
                _ => Line::Value(values.get(property.name)?.clone(), meaning),
            };
            Some((property.name.to_owned(), line))
        });
        Block {
            kind: part.kind.to_owned(),
            name: part.name.to_owned(),
            hangs: is_limb(part.kind).then(|| hangs(part)).flatten(),
            lines: lines.collect(),
        }
    });
    blocks.collect()
}

/// A value with another size, or turned.
pub(crate) fn fitted(
    value: &Value,
    kind: &str,
    property: &str,
    meaning: Meaning,
    fit: Fit,
) -> Value {
    let list = |v: Vec3| Value::List(v.to_array().map(|x| Value::Number(x.into())).into());
    let turned = |value: &Value| position(value).map(|way| list(fit.turn * way));
    match (meaning, value) {
        (Meaning::Same, _) => value.clone(),
        (Meaning::Way, _) => turned(value).unwrap_or_else(|| value.clone()),
        (Meaning::Places, Value::List(places)) => {
            let places = places.iter().map(|place| match position(place) {
                Some(p) => list(fit.turn * p * fit.size),
                None => place.clone(),
            });
            Value::List(places.collect())
        }
        // Where along the muscle comes before how thick it is there.
        (Meaning::Length, Value::List(spots)) if (kind, property) == ("muscle", "shape") => {
            let spots = spots.iter().map(|spot| match spot {
                Value::List(spot) if spot.len() >= 2 => {
                    let mut spot = spot.clone();
                    spot[1] = scaled(&spot[1], fit.size);
                    Value::List(spot)
                }
                other => other.clone(),
            });
            Value::List(spots.collect())
        }
        (_, value) => scaled(value, fit.size),
    }
}

pub(crate) fn scaled(value: &Value, by: f32) -> Value {
    match value {
        Value::Number(n) => Value::Number(n * f64::from(by)),
        Value::List(all) => Value::List(all.iter().map(|value| scaled(value, by)).collect()),
        other => other.clone(),
    }
}

pub(crate) fn written(value: &Value) -> String {
    let is_places = |all: &[Value]| all.iter().any(|value| matches!(value, Value::List(_)));
    let all = |all: &[Value]| all.iter().map(written).collect::<Vec<_>>().join(", ");
    match value {
        Value::Number(n) => Num::from((n * 1e4).round() / 1e4).to_string(),
        // Only a list of lists has to have square brackets around it, and rows of a skin
        // are never written from here.
        Value::List(inner) if is_places(inner) => {
            let tuples = inner.iter().map(|value| match value {
                Value::List(inner) => format!("({})", all(inner)),
                other => written(other),
            });
            format!("[{}]", tuples.collect::<Vec<_>>().join(", "))
        }
        Value::List(inner) => format!("[{}]", all(inner)),
        Value::Path(name) => name.clone(),
        Value::Color(color) => format!("#{color:06X}"),
        Value::Bool(is) => is.to_string(),
        Value::Other => String::new(),
    }
}

/// A value with new names for the parts in it. What comes after a dot is no part.
fn renamed_text(text: &str, names: &Names) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut result = String::new();
    let mut last = ' ';
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let end = if is_word(c) {
            rest.find(|c| !is_word(c)).unwrap_or(rest.len())
        } else {
            c.len_utf8()
        };
        let (word, after) = rest.split_at(end);
        let new = names.get(word).filter(|_| last != '.' && last != '#');
        result.push_str(new.map_or(word, |new| new));
        last = c;
        rest = after;
    }
    result
}
