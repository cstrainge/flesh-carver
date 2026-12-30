//! What the sliders of a creature do to its parts.
//!
//! A slider says what it does when it is at 1, such as `arm.radius *= 1.3`. At 0 it does
//! nothing, halfway up it does half of that, and below 0 the opposite. Factors are taken to
//! a power and all else is added up, so sliders can be moved in any order, no thickness ever
//! gets to nothing, and [`Change::undo`] finds the way back from any place.

use crate::body::{Properties, is_limb, parent_place, properties};
use crate::layers::{Creature, Part};
use crate::value::{Sliders, Value, evaluate};
use crate::{Notice, Source};
use flesh_syntax::Num;
use flesh_syntax::ast::{AssignOp, Expr};
use std::collections::BTreeMap;

type Triple = [f64; 3];

/// Properties of a limb that are spread evenly along it if they are a list.
const SPREAD: [&str; 14] = [
    "bow",
    "bow_side",
    "radius",
    "aspect",
    "pinch",
    "flatten",
    "tone",
    "crease",
    "wring",
    "loose",
    "fat",
    "solid",
    "core",
    "core_aspect",
];
/// Sizes. A slider multiplies them, so that it does as much to a part that has been made
/// bigger since.
const SIZES: [&str; 11] = [
    "radius",
    "aspect",
    "softness",
    "thickness",
    "size",
    "skin",
    "width",
    "wide",
    "muscle",
    "teeth_length",
    "teeth_thickness",
];
/// Directions. What is left of one must not be nothing.
const WAYS: [&str; 3] = ["front", "up", "toward"];
/// Lists of points and pairs.
const LISTS_OF_TUPLES: [&str; 8] = [
    "points",
    "outline",
    "rim",
    "shape",
    "bends",
    "from_offsets",
    "to_offsets",
    "edge",
];
/// Less than this is no difference.
const HAIR: f64 = 2e-5;

/// A number that comes this close to what it was after a slider was taken out of it has not
/// moved, and stays as it is in the file. Otherwise it would creep a little with every edit.
const SAME: f64 = 2e-7;
/// The logarithm of 50 times as long.
const EXTREME: f64 = 3.9;

/// What all sliders together do, by the name of the part and of the property.
pub(crate) type Changes = BTreeMap<(String, String), Change>;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Change {
    /// Something is multiplied, and then something is added.
    Number {
        factor: Option<Value>,
        plus: Option<Value>,
    },
    /// The points of a limb.
    Points(Bends),
}

/// What happens to the way from each point of a limb to the next. The first is the way from
/// what it grows from.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Bends {
    /// Logarithms of how much longer they get, each and all of them.
    stretch: Vec<f64>,
    all: f64,
    /// Axes that they turn about, as long as the angle.
    turn: Vec<Triple>,
    /// How far the whole limb moves.
    start: Triple,
}

/// The parts of a creature with every formula worked out, and nothing done to them yet.
pub(crate) type Worked<'c, 'a> = Vec<(&'c Part<'a>, Properties<'a>)>;

impl<'a> Creature<'a> {
    /// What the sliders do where they stand now.
    pub(crate) fn changes(&self, sliders: &Sliders<'_>, notices: &mut Vec<Notice>) -> Changes {
        let mut changes = Changes::new();
        let positions = self.reshaper_values(notices);
        for (slider, (at, _)) in self.reshapers.iter().zip(positions) {
            if at == 0.0 || (slider.is_layer && slider.state.is_hidden) {
                continue;
            }
            for &(source, line) in &slider.lines {
                let (Some(target), Some(op), Some(value)) =
                    (line.target(), line.op(), line.value())
                else {
                    continue;
                };
                let Some(Expr::Field { base, name }) = target.expr() else {
                    continue;
                };
                let part = base.text();
                let mut parts = self.parts.iter();
                let is_limb = parts.any(|p| p.name == part && is_limb(p.kind));
                let added = evaluate(source.with(value), sliders).and_then(|value| {
                    add(&mut changes, (&part, name, is_limb), op, &value, at)
                        .map_err(|message| source.notice(message))
                });
                if let Err(notice) = added {
                    notices.push(notice);
                }
            }
        }
        changes
    }

    /// Does what the sliders do to all parts that they have not been done to yet.
    pub(crate) fn reshape(
        &self,
        parts: &mut [(&Part<'a>, Properties<'a>)],
        changes: &Changes,
        notices: &mut Vec<Notice>,
    ) {
        for ((name, property), change) in changes {
            // A part that was cut off has nothing left to change.
            let Some((part, properties)) = parts.iter_mut().find(|(part, _)| part.name == name)
            else {
                continue;
            };
            if self.is_settled(part, property) {
                continue;
            }
            let count = count_points(properties);
            let old = properties.get(&**property);
            match change.apply(part.kind, property, old, count) {
                Some(new) => {
                    if let Some(property) = known(part, property) {
                        properties.insert(property, new);
                    }
                }
                None => {
                    let message = format!("a slider no longer fits the `{property}` of `{name}`");
                    notices.push(part.source.notice(message));
                }
            }
        }
    }

    /// Whether the numbers in the file are as the sliders have made them already.
    pub(crate) fn is_settled(&self, part: &Part<'_>, property: &str) -> bool {
        self.own_value(part, property).is_some()
    }

    /// Where the creature that is open for editing sets a property outright, and nothing
    /// adjusts that.
    pub(crate) fn own_value<'p>(&self, part: &Part<'p>, property: &str) -> Option<Source<'p>> {
        let settled = self.settled?;
        let property = part.properties.iter().find(|p| p.name == property)?;
        match property.steps[..] {
            [(AssignOp::Set, value)] if value.node.is_within(settled) => Some(value),
            _ => None,
        }
    }

    /// All parts as the file has them.
    pub(crate) fn worked_out(&self, sliders: &Sliders<'_>) -> Worked<'_, 'a> {
        let mut ignored = Vec::new();
        let parts = self.parts.iter();
        parts
            .map(|part| (part, properties(part, sliders, &mut ignored)))
            .collect()
    }
}

/// The name of a property, for as long as the creature is there.
fn known<'a>(part: &Part<'a>, property: &str) -> Option<&'a str> {
    let own = part.properties.iter().find(|p| p.name == property);
    own.map(|p| p.name)
        .or_else(|| usual(part.kind, property)?.0)
}

/// How many points a limb has.
pub(crate) fn count_points(properties: &Properties<'_>) -> usize {
    match properties.get("points") {
        Some(Value::List(points)) => points.len(),
        _ => 0,
    }
}

fn add(
    changes: &mut Changes,
    (part, property, is_limb): (&str, &str, bool),
    op: AssignOp,
    value: &Value,
    at: f64,
) -> Result<(), String> {
    let fail = |what: &str| Err(format!("a slider needs {what} for `{part}.{property}`"));
    let is_product = matches!(op, AssignOp::Mul | AssignOp::Div);
    let at = if matches!(op, AssignOp::Sub | AssignOp::Div) {
        -at
    } else {
        at
    };
    if is_limb && matches!(property, "stretch" | "turn" | "start") {
        let key = (part.to_owned(), "points".to_owned());
        let bends = Change::Points(Bends::default());
        let Change::Points(bends) = changes.entry(key).or_insert(bends) else {
            return fail("only one way to move them");
        };
        return match (property, value, is_product) {
            ("stretch", Value::List(items), true) => {
                let factors = items.iter().map(|item| item.number().filter(|n| *n > 0.0));
                let Some(factors) = factors.collect::<Option<Vec<_>>>() else {
                    return fail("numbers above 0");
                };
                longest(&mut bends.stretch, factors.len());
                for (sum, factor) in bends.stretch.iter_mut().zip(factors) {
                    *sum += factor.ln() * at;
                }
                Ok(())
            }
            ("turn", Value::List(items), false) => {
                let Some(turns) = items.iter().map(triple).collect::<Option<Vec<_>>>() else {
                    return fail("angles like `[(0, 0, 0), (0, 0, 20deg)]`");
                };
                longest(&mut bends.turn, turns.len());
                for (sum, turn) in bends.turn.iter_mut().zip(turns) {
                    *sum = plus(*sum, times(turn, at));
                }
                Ok(())
            }
            ("start", value, false) => match triple(value) {
                Some(by) => {
                    bends.start = plus(bends.start, times(by, at));
                    Ok(())
                }
                None => fail("a move like `(0, 0.1, 0)`"),
            },
            ("stretch", Value::Number(factor), true) if *factor > 0.0 => {
                bends.all += factor.ln() * at;
                Ok(())
            }
            ("stretch", ..) => fail("a number or a list after `*=`"),
            _ => fail("a value after `+=`"),
        };
    }
    if property == "points" {
        return fail("`stretch`, `turn` and `start` instead");
    }
    let share = match is_product {
        true => map(value, &|x| (x > 0.0).then(|| x.powf(at))),
        false => map(value, &|x| Some(x * at)),
    };
    let Some(share) = share else {
        return fail("numbers, and those after `*=` above 0");
    };
    let key = (part.to_owned(), property.to_owned());
    let nothing = Change::Number {
        factor: None,
        plus: None,
    };
    let Change::Number { factor, plus } = changes.entry(key).or_insert(nothing) else {
        return fail("only one way to move them");
    };
    let (sum, neutral) = match is_product {
        true => (factor, 1.0),
        false => (plus, 0.0),
    };
    let next = match sum.take() {
        None => Some(share),
        Some(old) => {
            let both = [&old, &share].map(length_of);
            let is_uneven = both[0] != both[1] && both[0].min(both[1]) > 0;
            let [old, share] = match is_limb && is_uneven && SPREAD.contains(&property) {
                true => [old, share].map(|value| spread(&value, both[0].max(both[1]))),
                false => [Some(old), Some(share)],
            };
            old.zip(share).and_then(|(old, share)| {
                join(&old, &share, Some(neutral), &|a, b| {
                    if is_product { a * b } else { a + b }
                })
            })
        }
    };
    match next {
        Some(next) => {
            *sum = Some(next);
            Ok(())
        }
        None => fail("numbers that fit those of the other sliders"),
    }
}

impl Change {
    /// What the sliders make of a value. `None` if they do not fit it.
    pub fn apply(
        &self,
        kind: &str,
        property: &str,
        old: Option<&Value>,
        count: usize,
    ) -> Option<Value> {
        match self {
            Change::Points(bends) => bends.apply(old?),
            Change::Number { factor, plus } => {
                let old = self.laid_out(kind, property, old, count)?;
                let new = match factor {
                    None => old.clone(),
                    Some(factor) => fit(property, &old, factor, 1.0, &|a, b| a * b)?,
                };
                let new = match plus {
                    None => new,
                    Some(by) => fit(property, &new, by, 0.0, &|a, b| a + b)?,
                };
                let is_lost =
                    WAYS.contains(&property) && triple(&new).is_none_or(|way| length(way) < 0.02);
                Some(if is_lost { old } else { new })
            }
        }
    }

    /// The value that the sliders have made this one of.
    pub fn undo(
        &self,
        kind: &str,
        property: &str,
        new: Option<&Value>,
        count: usize,
    ) -> Option<Value> {
        match self {
            Change::Points(bends) => bends.undo(new?),
            Change::Number { factor, plus } => {
                let new = self.laid_out(kind, property, new, count)?;
                let old = match plus {
                    None => new,
                    Some(by) => fit(property, &new, by, 0.0, &|a, b| a - b)?,
                };
                match factor {
                    None => Some(old),
                    Some(factor) => fit(property, &old, factor, 1.0, &|a, b| a / b),
                }
            }
        }
    }

    /// The value with a number for each point, if the sliders have one for each too.
    fn laid_out(
        &self,
        kind: &str,
        property: &str,
        value: Option<&Value>,
        count: usize,
    ) -> Option<Value> {
        let value = match value {
            Some(value) => value.clone(),
            None => usual(kind, property)?.1,
        };
        let is_list = |change: &Option<Value>| matches!(change, Some(Value::List(_)));
        let has_lists = match self {
            Change::Number { factor, plus } => is_list(factor) || is_list(plus),
            Change::Points(_) => false,
        };
        if !has_lists || !is_limb(kind) || count == 0 {
            return Some(value);
        }
        if SPREAD.contains(&property) {
            // Some limbs have more numbers than joints, for a finer shape.
            spread(&value, count.max(length_of(&value)))
        } else if let Some(usual) = on_each_bone(property) {
            on_bones(&value, count, usual)
        } else {
            Some(value)
        }
    }
}

/// How many numbers a list has.
fn length_of(value: &Value) -> usize {
    match value {
        Value::List(items) => items.len(),
        _ => 0,
    }
}

/// So many numbers, evenly along the limb.
pub(crate) fn spread(value: &Value, count: usize) -> Option<Value> {
    let numbers = match value {
        Value::Number(n) => vec![*n],
        Value::List(items) => items.iter().map(Value::number).collect::<Option<_>>()?,
        _ => return None,
    };
    if numbers.is_empty() {
        return None;
    }
    let last = (count - 1).max(1) as f64;
    let at = |i: usize| {
        let at = i as f64 / last * (numbers.len() - 1) as f64;
        // Decimals must not change a number that is there.
        let near = at.round();
        let at = if (at - near).abs() < 1e-9 { near } else { at };
        let low = at.floor() as usize;
        let high = (low + 1).min(numbers.len() - 1);
        numbers[low] + (numbers[high] - numbers[low]) * at.fract()
    };
    Some(Value::List(
        (0..count).map(|i| Value::Number(at(i))).collect(),
    ))
}

/// One number for each bone. Those that are not there have no muscle.
fn on_bones(value: &Value, count: usize, usual: f64) -> Option<Value> {
    let mut items = match value {
        Value::Number(_) => vec![value.clone(); count - 1],
        Value::List(items) => items.clone(),
        _ => return None,
    };
    items.resize((count - 1).max(1), Value::Number(usual));
    Some(Value::List(items))
}

/// What a list with one number for each bone has for those past its end. `None` if the
/// property is not such a list.
pub(crate) fn on_each_bone(property: &str) -> Option<f64> {
    match property {
        "muscle" => Some(0.0),
        "bulge_at" => Some(0.5),
        _ => None,
    }
}

/// What a property is without a line for it, and its name.
fn usual(kind: &str, property: &str) -> Option<(Option<&'static str>, Value)> {
    let up = |x: f64, y: f64, z: f64| Value::List([x, y, z].map(Value::Number).into());
    let number = |name, n| (Some(name), Value::Number(n));
    Some(match (kind, property) {
        ("spline" | "bone", "aspect") => number("aspect", 1.0),
        ("spline" | "bone", "pinch") => number("pinch", 0.0),
        ("spline" | "bone", "flatten") => number("flatten", 0.0),
        ("spline" | "bone", "tone") => number("tone", 0.5),
        ("spline" | "bone", "crease") => number("crease", 0.0),
        ("spline" | "bone", "wring") => number("wring", 1.0),
        ("bone", "bow") => number("bow", 0.0),
        ("bone", "bow_side") => number("bow_side", 0.0),
        ("spline" | "bone", "core") => number("core", f64::from(flesh_kernel::Armature::CORE)),
        ("spline" | "bone", "core_aspect") => number("core_aspect", 1.0),
        ("spline" | "bone", "loose") => number("loose", 0.0),
        ("spline" | "bone", "fat") => number("fat", 0.0),
        ("spline" | "bone", "solid") => number("solid", 0.0),
        ("spline" | "bone", "softness") => number("softness", 0.0),
        ("spline" | "bone", "glide") => number("glide", 0.0),
        ("bone", "bulge_at") => number("bulge_at", 0.5),
        ("bone", "muscle") => (Some("muscle"), Value::List(Vec::new())),
        ("spline" | "bone", "front") => (Some("front"), up(0.0, 0.0, 1.0)),
        ("layer", "amount") => number("amount", 0.0),
        ("muscle", "around") => number("around", 0.0),
        ("muscle", "flat") => number("flat", 0.0),
        ("muscle", "tone") => number("tone", 0.5),
        ("muscle", "soft") => number("soft", 0.0),
        ("muscle", "taut") => number("taut", 0.0),
        ("muscle", "deep") => number("deep", 0.0),
        ("muscle", "free") => number("free", 0.0),
        ("muscle", "wide") => (Some("wide"), Value::List(vec![Value::Number(1.0); 2])),
        ("plate" | "rod", "swell") => number("swell", 0.0),
        ("plate" | "rod", "loose") => number("loose", 0.0),
        ("plate" | "rod", "dome") => number("dome", 0.0),
        ("plate" | "rod", "lift") => (Some("lift"), up(0.0, 0.0, 0.0)),
        ("eye", "open") => number("open", 0.75),
        ("eye", "tilt") => number("tilt", 0.0),
        ("eye", "bulge") => number("bulge", 0.0),
        ("eye", "meet") => number("meet", 0.0),
        ("head", "up") => (Some("up"), up(0.0, 1.0, 0.0)),
        ("head", "mouth_open") => number("mouth_open", 0.0),
        ("head", "mouth_smile") => number("mouth_smile", 0.0),
        ("head", "mouth_stop") => number("mouth_stop", 1.1),
        ("head", "mouth_overbite") => number("mouth_overbite", 0.0),
        ("head", "teeth_cross") => number("teeth_cross", 0.0),
        ("head", "teeth_sockets") => number("teeth_sockets", 0.0),
        ("tarp", "hollow") => number("hollow", 0.0),
        _ => return None,
    })
}

fn map(value: &Value, of: &dyn Fn(f64) -> Option<f64>) -> Option<Value> {
    match value {
        Value::Number(n) => of(*n).filter(|n| n.is_finite()).map(Value::Number),
        Value::List(items) => {
            let items = items.iter().map(|item| map(item, of));
            items.collect::<Option<_>>().map(Value::List)
        }
        _ => None,
    }
}

/// Puts two values together number by number. One number goes for all of a list. Lists that
/// are not as long as each other are filled up with `neutral`, if there is one.
fn join(a: &Value, b: &Value, neutral: Option<f64>, of: &dyn Fn(f64, f64) -> f64) -> Option<Value> {
    Some(match (a, b) {
        (Value::Number(a), Value::Number(b)) => Value::Number(of(*a, *b)),
        (Value::List(a), Value::Number(_)) => Value::List(
            a.iter()
                .map(|a| join(a, b, neutral, of))
                .collect::<Option<_>>()?,
        ),
        (Value::Number(_), Value::List(b)) => Value::List(
            b.iter()
                .map(|b| join(a, b, neutral, of))
                .collect::<Option<_>>()?,
        ),
        (Value::List(a), Value::List(b)) => {
            if a.len() != b.len() && neutral.is_none() {
                return None;
            }
            let fill = Value::Number(neutral.unwrap_or(0.0));
            let at = |list: &[Value], i: usize| list.get(i).unwrap_or(&fill).clone();
            let count = a.len().max(b.len());
            let items = (0..count).map(|i| join(&at(a, i), &at(b, i), neutral, of));
            Value::List(items.collect::<Option<_>>()?)
        }
        _ => return None,
    })
}

/// Does a change to a value, which stays as long as it is.
fn fit(
    property: &str,
    value: &Value,
    change: &Value,
    neutral: f64,
    of: &dyn Fn(f64, f64) -> f64,
) -> Option<Value> {
    match (value, change) {
        // A place on a limb.
        (Value::Path(place), Value::Number(by)) => {
            let (limb, at) = on_limb(place)?;
            Some(Value::Path(place_at(limb, of(at, *by))))
        }
        (Value::List(items), Value::List(by))
            if items.len() != by.len() && SPREAD.contains(&property) =>
        {
            join(value, &spread(change, items.len())?, None, of)
        }
        (Value::List(items), Value::List(by))
            if items.len() != by.len() && on_each_bone(property).is_some() =>
        {
            let mut by = by.clone();
            by.resize(items.len(), Value::Number(neutral));
            join(value, &Value::List(by), None, of)
        }
        // A number cannot turn into a list where only a number makes sense.
        (Value::Number(_), Value::List(_)) => None,
        _ => join(value, change, None, of),
    }
}

/// The limb and the number of `arm.points[1.5]`.
fn on_limb(place: &str) -> Option<(&str, f64)> {
    let (limb, _) = place.split_once(".points[")?;
    Some((limb, parent_place(place, 0)?))
}

fn place_at(limb: &str, at: f64) -> String {
    format!("{limb}.points[{}]", at.max(0.0))
}

fn triple(value: &Value) -> Option<Triple> {
    let Value::List(items) = value else {
        return None;
    };
    match &items[..] {
        [x, y, z] => Some([x.number()?, y.number()?, z.number()?]),
        _ => None,
    }
}

fn listed(points: &[Triple]) -> Value {
    let point = |point: &Triple| Value::List(point.map(Value::Number).into());
    Value::List(points.iter().map(point).collect())
}

fn plus(a: Triple, b: Triple) -> Triple {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn times(a: Triple, by: f64) -> Triple {
    a.map(|a| a * by)
}

fn minus(a: Triple, b: Triple) -> Triple {
    plus(a, times(b, -1.0))
}

fn dot(a: Triple, b: Triple) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Triple, b: Triple) -> Triple {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: Triple) -> f64 {
    dot(a, a).sqrt()
}

/// Turns a way about an axis that is as long as the angle.
fn turned(way: Triple, turn: Triple) -> Triple {
    let angle = length(turn);
    if angle < 1e-12 {
        return way;
    }
    let axis = times(turn, 1.0 / angle);
    let (sin, cos) = angle.sin_cos();
    let along = times(axis, dot(axis, way) * (1.0 - cos));
    plus(plus(times(way, cos), times(cross(axis, way), sin)), along)
}

/// One turn that does the same as two after each other, and is as close to the first as it can
/// be.
fn one_after(first: Triple, second: Triple) -> Triple {
    if length(second) < 1e-12 {
        return first;
    }
    let half = |turn: Triple| {
        let angle = length(turn);
        let (sin, cos) = (0.5 * angle).sin_cos();
        (times(turn, sin / angle.max(1e-12)), cos)
    };
    let ((a, s), (b, t)) = (half(first), half(second));
    let axis = plus(plus(times(a, t), times(b, s)), cross(b, a));
    let sin = length(axis);
    let angle = 2.0 * sin.atan2(s * t - dot(a, b));
    if sin < 1e-12 {
        // All the way around is as good as nothing, about any axis.
        let rounds = (length(first) / std::f64::consts::TAU).round();
        let way = times(first, 1.0 / length(first).max(1e-12));
        return times(way, rounds * std::f64::consts::TAU);
    }
    let axis = times(axis, 1.0 / sin);
    let rounds = ((dot(first, axis) - angle) / std::f64::consts::TAU).round();
    times(axis, angle + rounds * std::f64::consts::TAU)
}

/// The shortest turn from one way to another.
fn turn_between(from: Triple, to: Triple) -> Triple {
    let axis = cross(from, to);
    let (sin, cos) = (length(axis), dot(from, to));
    let angle = sin.atan2(cos);
    if sin > 1e-9 * length(from) * length(to) {
        return times(axis, angle / sin);
    }
    if cos >= 0.0 {
        return [0.0; 3];
    }
    // Right around. Any axis across it will do.
    let aside = if from[0].abs() < 0.8 * length(from) {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let axis = cross(from, aside);
    times(axis, std::f64::consts::PI / length(axis))
}

fn longest<T: Default + Clone>(list: &mut Vec<T>, count: usize) {
    if list.len() < count {
        list.resize(count, T::default());
    }
}

impl Bends {
    fn apply(&self, points: &Value) -> Option<Value> {
        self.walk(
            points,
            |way, i| {
                let long = self.longer(i).exp();
                times(turned(way, self.turn_at(i)), long)
            },
            self.start,
            [0.0; 3],
        )
    }

    fn undo(&self, points: &Value) -> Option<Value> {
        self.walk(
            points,
            |way, i| {
                let long = (-self.longer(i)).exp();
                times(turned(way, times(self.turn_at(i), -1.0)), long)
            },
            [0.0; 3],
            times(self.start, -1.0),
        )
    }

    fn longer(&self, i: usize) -> f64 {
        self.all + self.stretch.get(i).copied().unwrap_or(0.0)
    }

    fn turn_at(&self, i: usize) -> Triple {
        self.turn.get(i).copied().unwrap_or_default()
    }

    /// Goes from point to point. The first way starts `before` it is changed or `after`
    /// that.
    fn walk(
        &self,
        points: &Value,
        change: impl Fn(Triple, usize) -> Triple,
        after: Triple,
        before: Triple,
    ) -> Option<Value> {
        let Value::List(items) = points else {
            return None;
        };
        let points = items.iter().map(triple).collect::<Option<Vec<_>>>()?;
        let first = *points.first()?;
        let mut at = plus(change(plus(first, before), 0), after);
        let mut moved = vec![at];
        for (i, ends) in points.windows(2).enumerate() {
            at = plus(at, change(minus(ends[1], ends[0]), i + 1));
            moved.push(at);
        }
        Some(listed(&moved))
    }
}

/// Why two shapes of a creature cannot be the two ends of a slider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    /// This part is new.
    New(String),
    /// This part is gone.
    Gone(String),
    /// This limb has more or fewer joints.
    Joints(String),
    /// They look the same.
    Same,
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let undo = "Undo that, then try again.";
        match self {
            Mismatch::New(part) => {
                write!(f, "A slider can't add parts, and {part} is new. {undo}")
            }
            Mismatch::Gone(part) => {
                write!(
                    f,
                    "A slider can't take parts off, and {part} is gone. {undo}"
                )
            }
            Mismatch::Joints(limb) => write!(
                f,
                "A slider can't add joints or take them out, and {limb} has a different number \
                 now. {undo}"
            ),
            Mismatch::Same => write!(f, "Nothing has a new shape yet. Reshape something first."),
        }
    }
}

impl std::error::Error for Mismatch {}

/// The lines of a slider, and what it had to leave out.
#[derive(Default)]
pub(crate) struct Difference {
    pub lines: Vec<String>,
    /// What changed that a slider cannot change, such as a color.
    pub left_out: Vec<String>,
    /// Whether a bone gets so much longer or shorter that numbers in a file are too coarse to
    /// find the way back.
    pub is_extreme: bool,
}

/// What a slider has to do to get from one shape to another.
pub(crate) fn difference(
    before: &Worked<'_, '_>,
    after: &Worked<'_, '_>,
    others: &Changes,
) -> Result<Difference, Mismatch> {
    let all = difference_at(before, after, [others, others], 1.0)?;
    if all.lines.is_empty() {
        return Err(Mismatch::Same);
    }
    Ok(all)
}

/// The same for a slider that is not at 1 but `at` somewhere else. It can be nothing at all.
///
/// Both shapes are without what other sliders do. `others` is what that is, and what those and
/// this one did together until now. Turns add up as axes, which is not the same as turning one
/// time after the other, so what this slider has to do depends on where the others are.
pub(crate) fn difference_at(
    before: &Worked<'_, '_>,
    after: &Worked<'_, '_>,
    [others, all]: [&Changes; 2],
    at: f64,
) -> Result<Difference, Mismatch> {
    let find = |parts: &Worked<'_, '_>, name: &str| parts.iter().any(|(p, _)| p.name == name);
    if let Some((part, _)) = before.iter().find(|(part, _)| !find(after, part.name)) {
        return Err(Mismatch::Gone(part.name.to_owned()));
    }
    let mut lines = Vec::new();
    let mut left_out = Vec::new();
    let mut is_extreme = false;
    for (part, new) in after {
        let name = part.name;
        let old = before.iter().find(|(old, _)| old.name == name);
        let nothing = Properties::new();
        let old = match old {
            Some((_, old)) => old,
            // The first touch of the Fat tool adds this.
            None if crate::body::is_fat(part.kind, name) => &nothing,
            None => return Err(Mismatch::New(name.to_owned())),
        };
        let count = count_points(new);
        if is_limb(part.kind) {
            let is_rooted = new.contains_key("parent");
            match (old.get("points"), new.get("points")) {
                (Some(a), Some(b)) => {
                    let key = (name.to_owned(), "points".to_owned());
                    let bends = [others, all].map(|changes| match changes.get(&key) {
                        Some(Change::Points(bends)) => bends.clone(),
                        _ => Bends::default(),
                    });
                    let bends = bends_between(a, b, is_rooted, &bends);
                    let bends = bends.ok_or_else(|| Mismatch::Joints(name.to_owned()))?;
                    let bends = bends.whole(at);
                    is_extreme |= bends.stretch.iter().any(|long| long.abs() > EXTREME);
                    lines.extend(bends.lines(name));
                }
                _ => return Err(Mismatch::Joints(name.to_owned())),
            }
        }
        let mut names: Vec<_> = old.keys().chain(new.keys()).copied().collect();
        names.sort_unstable();
        names.dedup();
        names.retain(|property| *property != "points");
        for property in names {
            // Something that is added is added after others have multiplied it.
            let key = (name.to_owned(), property.to_owned());
            let factor = match others.get(&key) {
                Some(Change::Number {
                    factor: Some(factor),
                    ..
                }) if old.get(property) != new.get(property) => Some(Change::Number {
                    factor: Some(factor.clone()),
                    plus: None,
                }),
                _ => None,
            };
            let [a, b] = [old, new].map(|values| {
                let value = values.get(property);
                let grown = factor
                    .as_ref()
                    .and_then(|factor| factor.apply(part.kind, property, value, count));
                grown.or_else(|| value.cloned())
            });
            match compare(part.kind, property, a.as_ref(), b.as_ref(), (count, at)) {
                Some(None) => {}
                Some(Some(line)) => lines.push(format!("{name}.{property} {line}")),
                None => left_out.push(format!("{name}'s {}", property.replace('_', " "))),
            }
        }
    }
    Ok(Difference {
        lines,
        left_out,
        is_extreme,
    })
}

/// How to get from one value to another, such as `*= 1.2`. `Some(None)` if they are the
/// same, and `None` if there is no way. That is what is done to a slider that is `at` this.
fn compare(
    kind: &str,
    property: &str,
    old: Option<&Value>,
    new: Option<&Value>,
    (count, at): (usize, f64),
) -> Option<Option<String>> {
    if old == new {
        return Some(None);
    }
    let default = usual(kind, property).map(|(_, value)| value);
    let old = old.or(default.as_ref())?;
    let new = new.or(default.as_ref())?;
    if let (Value::Path(a), Value::Path(b)) = (old, new) {
        let ((from, a), (to, b)) = (on_limb(a)?, on_limb(b)?);
        if from != to {
            return None;
        }
        let by = b - a;
        return Some((by.abs() > HAIR).then(|| format!("+= {}", fine(by / at))));
    }
    let is_list = matches!((old, new), (Value::List(_), _) | (_, Value::List(_)));
    // Some limbs have more numbers than joints, for a finer shape.
    let dense = count.max(length_of(old)).max(length_of(new));
    let even = |value: &Value| {
        if is_limb(kind) && is_list && SPREAD.contains(&property) {
            spread(value, dense)
        } else if let Some(usual) = on_each_bone(property).filter(|_| is_limb(kind)) {
            on_bones(value, count, usual)
        } else {
            Some(value.clone())
        }
    };
    let (old, new) = (even(old)?, even(new)?);
    let is_same = std::cell::Cell::new(true);
    let is_above = std::cell::Cell::new(true);
    let by = join(&old, &new, None, &|a, b| {
        is_same.set(is_same.get() && (a - b).abs() < HAIR);
        is_above.set(is_above.get() && a > 1e-6 && b > 1e-6);
        (b - a) / at
    })?;
    if is_same.get() {
        return Some(None);
    }
    let is_scaled = SIZES.contains(&property) && is_above.get();
    let (op, by) = match is_scaled {
        true => (
            "*=",
            join(&old, &new, None, &|a, b| (b / a).powf(1.0 / at))?,
        ),
        false => ("+=", by),
    };
    Some(Some(format!("{op} {}", written(property, &by, &fine))))
}

fn bends_between(
    old: &Value,
    new: &Value,
    is_rooted: bool,
    [others, all]: &[Bends; 2],
) -> Option<Bends> {
    let points = |value: &Value| match value {
        Value::List(items) => items.iter().map(triple).collect::<Option<Vec<_>>>(),
        _ => None,
    };
    let (old, new) = (points(old)?, points(new)?);
    if old.len() != new.len() || old.is_empty() {
        return None;
    }
    let count = old.len();
    let mut bends = Bends {
        stretch: vec![0.0; count],
        all: 0.0,
        turn: vec![[0.0; 3]; count],
        start: [0.0; 3],
    };
    for i in 0..count {
        let way = |points: &[Triple]| match i {
            0 => points[0],
            _ => minus(points[i], points[i - 1]),
        };
        let (from, to) = (way(&old), way(&new));
        if length(minus(to, from)) < HAIR {
            continue;
        }
        // A limb that starts right on a joint has no way there to be stretched.
        if i == 0 && (!is_rooted || length(from) < 5e-3 || length(to) < 5e-3) {
            let by = turned(minus(to, from), others.turn_at(0));
            bends.start = times(by, others.longer(0).exp());
            continue;
        }
        bends.stretch[i] = (length(to).max(1e-6) / length(from).max(1e-6)).ln();
        // Where the way has to point in the end, and the turn from all sliders together that
        // takes it there and is closest to what it was.
        let by = others.turn_at(i);
        let last = all.turn_at(i);
        let rest = turn_between(turned(from, last), turned(to, by));
        bends.turn[i] = minus(one_after(last, rest), by);
    }
    Some(bends)
}

impl Bends {
    /// All of it, if this is what it does `at` some place.
    fn whole(mut self, at: f64) -> Self {
        self.all /= at;
        for long in &mut self.stretch {
            *long /= at;
        }
        for turn in self.turn.iter_mut().chain([&mut self.start]) {
            *turn = times(*turn, 1.0 / at);
        }
        self
    }

    fn lines(&self, limb: &str) -> Vec<String> {
        let mut lines = Vec::new();
        if self.stretch.iter().any(|long| long.abs() > 1e-5) {
            let factors: Vec<_> = self.stretch.iter().map(|long| factor(long.exp())).collect();
            lines.push(format!("{limb}.stretch *= [{}]", factors.join(", ")));
        }
        if self.turn.iter().any(|turn| length(*turn) > 1e-5) {
            let turns: Vec<_> = self.turn.iter().map(|turn| degrees(*turn)).collect();
            lines.push(format!("{limb}.turn += [{}]", turns.join(", ")));
        }
        if length(self.start) > HAIR {
            let [x, y, z] = self.start.map(fine);
            lines.push(format!("{limb}.start += ({x}, {y}, {z})"));
        }
        lines
    }
}

/// Another slider may undo most of a small factor, and then all that was rounded off shows.
fn factor(x: f64) -> String {
    fine_to(x, 1e-7 * x.abs())
}

fn degrees(turn: Triple) -> String {
    let [x, y, z] = turn.map(|angle| match fine(angle.to_degrees()) {
        zero if zero == "0" => zero,
        angle => angle + "deg",
    });
    format!("({x}, {y}, {z})")
}

/// A number as a person would write it.
pub(crate) fn short(x: f64) -> String {
    Num::from(x).to_string()
}

/// A number that others are multiplied with or added to, as short as it can be without anyone
/// seeing the difference.
///
/// A size that is set to 22.5 mm on a limb with sliders is stored without what they do. That is
/// rarely a round number, and if it were rounded to one, the size would come back as 22.45 mm.
pub(crate) fn fine(x: f64) -> String {
    fine_to(x, f64::max(5e-8, 1e-7 * x.abs()))
}

/// With as few decimals as it takes to be this close, but at least as many as [`short`] has.
fn fine_to(x: f64, slack: f64) -> String {
    let texts = (4..=16).map(|decimals| format!("{x:.decimals$}"));
    let is_close = |text: &String| {
        let there = text.parse::<f64>();
        there.is_ok_and(|there| (there - x).abs() <= slack)
    };
    let mut texts = texts.filter(is_close);
    let Some(text) = texts.next() else {
        return short(x);
    };
    match text.trim_end_matches('0').trim_end_matches('.') {
        "-0" => "0".to_owned(),
        text => text.to_owned(),
    }
}

/// A value as text, with tuples where the format has them.
pub(crate) fn written(property: &str, value: &Value, number: &dyn Fn(f64) -> String) -> String {
    let is_tuple = WAYS.contains(&property)
        || matches!(property, "from_offset" | "to_offset" | "lift" | "hook")
        || matches!(property, "slide" | "turn" | "when");
    write(value, is_tuple, LISTS_OF_TUPLES.contains(&property), number)
}

fn write(
    value: &Value,
    is_tuple: bool,
    holds_tuples: bool,
    number: &dyn Fn(f64) -> String,
) -> String {
    match value {
        Value::Number(n) => number(*n),
        Value::Path(path) => path.clone(),
        Value::List(items) => {
            let items = items
                .iter()
                .map(|item| write(item, holds_tuples, false, number));
            let items = items.collect::<Vec<_>>().join(", ");
            match is_tuple {
                true => format!("({items})"),
                false => format!("[{items}]"),
            }
        }
        _ => String::new(),
    }
}

/// The text of a value with new numbers in it. Spacing stays, and so does what has not
/// changed. A formula gets something added.
pub(crate) fn rewritten(
    source: Source<'_>,
    sliders: &Sliders<'_>,
    property: &str,
    new: &Value,
    number: &dyn Fn(f64) -> String,
) -> String {
    let whole = source.node.span();
    let mut spots = Vec::new();
    if !replaced(source, sliders, new, number, &mut spots) {
        return written(property, new, number);
    }
    let text = source.node.text();
    let mut done = 0;
    let mut result = String::new();
    for (span, new) in spots {
        result += &text[done..span.start - whole.start];
        result += &new;
        done = span.end - whole.start;
    }
    result + &text[done..]
}

fn replaced(
    source: Source<'_>,
    sliders: &Sliders<'_>,
    new: &Value,
    number: &dyn Fn(f64) -> String,
    spots: &mut Vec<(std::ops::Range<usize>, String)>,
) -> bool {
    match (source.node.expr(), new) {
        (Some(Expr::List(nodes) | Expr::Tuple(nodes)), Value::List(items))
            if nodes.len() == items.len() =>
        {
            nodes
                .into_iter()
                .zip(items)
                .all(|(node, item)| replaced(source.with(node), sliders, item, number, spots))
        }
        (Some(_), Value::Number(new)) => {
            let Ok(Value::Number(old)) = evaluate(source, sliders) else {
                return false;
            };
            if (old - new).abs() < f64::max(SAME, 2.0 * SAME * old.abs()) {
                return true;
            }
            let is_plain = match source.node.expr() {
                Some(Expr::Number { .. }) => true,
                Some(Expr::Neg(inner)) => matches!(inner.expr(), Some(Expr::Number { .. })),
                _ => false,
            };
            let text = match is_plain {
                true => number(*new),
                false if (old - new).abs() < HAIR => return true,
                false => format!("{} + {}", source.node.text(), number(new - old)),
            };
            spots.push((source.node.span(), text));
            true
        }
        (Some(_), Value::Path(new)) => {
            spots.push((source.node.span(), new.clone()));
            true
        }
        _ => false,
    }
}
