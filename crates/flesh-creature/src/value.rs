use crate::{Notice, Source};
use flesh_syntax::ast::{Arg, AssignOp, BinaryOp, Expr};
use std::collections::HashMap;

pub(crate) type Sliders<'a> = HashMap<&'a str, f64>;

/// What a formula comes to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    /// Angles are in radians: `180deg` is pi.
    Number(f64),
    List(Vec<Value>),
    /// The name of something else in the creature, such as `spine.tip`.
    Path(String),
    /// As light, not as it is written: `#808080` is 0.216.
    Color([f32; 3]),
    /// A string or boolean. Nothing uses these yet.
    Other,
}

impl Value {
    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }
}

/// Works out a formula. The error is a notice that points at the bad part.
pub(crate) fn evaluate(source: Source<'_>, sliders: &Sliders<'_>) -> Result<Value, Notice> {
    let sub = |node| evaluate(source.with(node), sliders);
    let all = |nodes: Vec<_>| nodes.into_iter().map(sub).collect::<Result<_, _>>();
    let fail = |message: String| Err(source.notice(message));

    let Some(expr) = source.node.expr() else {
        return fail("this value is incomplete".into());
    };
    match expr {
        Expr::Number { value, degrees } => Ok(Value::Number(if degrees {
            value.to_radians()
        } else {
            value
        })),
        Expr::Name(name) => Ok(match sliders.get(name) {
            Some(value) => Value::Number(*value),
            None => Value::Path(name.to_owned()),
        }),
        Expr::Field { base, name } => match sub(base)? {
            Value::Path(path) => Ok(Value::Path(format!("{path}.{name}"))),
            _ => fail(format!("`{}` has no `{name}`", base.text())),
        },
        Expr::Index { base, index } => {
            let at = sub(index)?.number().filter(|n| *n >= 0.0);
            let Some(at) = at else {
                return fail("an index must be a number from 0 up".into());
            };
            match sub(base)? {
                // A limb can be attached between two points.
                Value::Path(path) => Ok(Value::Path(format!("{path}[{at}]"))),
                Value::List(_) if at.fract() != 0.0 => {
                    fail("an index must be a whole number".into())
                }
                Value::List(mut items) if at < items.len() as f64 => {
                    Ok(items.swap_remove(at as usize))
                }
                _ => fail(format!("`{}` has no item {at}", base.text())),
            }
        }
        // What a joint does is a name with numbers.
        Expr::Call { callee, args } if matches!(&*callee.text(), "hinge" | "cone") => {
            let mut items = vec![Value::Path(callee.text().to_string())];
            for arg in &args {
                items.push(sub(arg.value)?);
            }
            Ok(Value::List(items))
        }
        Expr::Call { callee, args } => {
            let result = call(&callee.text(), &args, |arg| Ok(sub(arg.value)?.number()))?;
            result.map(Value::Number).or_else(fail)
        }
        Expr::Paren(inner) => sub(inner),
        Expr::Tuple(items) | Expr::List(items) => Ok(Value::List(all(items)?)),
        Expr::Neg(inner) => {
            combine(BinaryOp::Mul, &sub(inner)?, &Value::Number(-1.0)).or_else(fail)
        }
        Expr::Binary { op, lhs, rhs } => combine(op, &sub(lhs)?, &sub(rhs)?).or_else(fail),
        Expr::Color(color) => Ok(Value::Color([16, 8, 0].map(|shift| {
            let shade = (color >> shift & 255) as f32 / 255.0;
            match shade <= 0.04045 {
                true => shade / 12.92,
                false => ((shade + 0.055) / 1.055).powf(2.4),
            }
        }))),
        Expr::Str(_) | Expr::Bool(_) => Ok(Value::Other),
    }
}

/// The functions a formula can use. The outer error comes from an argument, and
/// the inner one from the call itself.
fn call<'a>(
    name: &str,
    args: &[Arg<'a>],
    number: impl Fn(&Arg<'a>) -> Result<Option<f64>, Notice>,
) -> Result<Result<f64, String>, Notice> {
    let arity = match name {
        "floor" | "abs" => 1,
        "min" | "max" => 2,
        "lerp" | "clamp" | "smoothstep" => 3,
        _ => return Ok(Err(format!("there is no function called `{name}`"))),
    };
    if args.len() != arity || args.iter().any(|a| a.name.is_some()) {
        return Ok(Err(format!("`{name}` takes {arity} plain values")));
    }
    let mut values = [0.0; 3];
    for (value, arg) in values.iter_mut().zip(args) {
        match number(arg)? {
            Some(n) => *value = n,
            None => return Ok(Err(format!("`{}` is not a number", arg.value.text()))),
        }
    }
    let [a, b, c] = values;
    Ok(Ok(match name {
        "floor" => a.floor(),
        "abs" => a.abs(),
        "min" => a.min(b),
        "max" => a.max(b),
        "lerp" => a + (b - a) * c,
        "clamp" => a.max(b).min(c),
        // Edges that meet make a step.
        _ if a == b => f64::from(c >= a),
        _ => {
            let t = ((c - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
    }))
}

/// Does arithmetic. A list combines item by item, with a number or with another
/// list of the same length.
fn combine(op: BinaryOp, a: &Value, b: &Value) -> Result<Value, String> {
    let each = |pairs: &mut dyn Iterator<Item = (&Value, &Value)>| {
        pairs
            .map(|(a, b)| combine(op, a, b))
            .collect::<Result<_, _>>()
            .map(Value::List)
    };
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            let result = match op {
                BinaryOp::Add => a + b,
                BinaryOp::Sub => a - b,
                BinaryOp::Mul => a * b,
                BinaryOp::Div => a / b,
            };
            match result.is_finite() {
                true => Ok(Value::Number(result)),
                false if *b == 0.0 => Err("this divides by zero".into()),
                false => Err("this number is too large".into()),
            }
        }
        (Value::List(a), Value::List(b)) if a.len() == b.len() => each(&mut a.iter().zip(b)),
        (Value::List(a), Value::List(b)) => Err(format!(
            "a list of {} does not match a list of {}",
            a.len(),
            b.len()
        )),
        (Value::List(a), Value::Number(_)) => each(&mut a.iter().map(|a| (a, b))),
        (Value::Number(_), Value::List(b)) => each(&mut b.iter().map(|b| (a, b))),
        (Value::Path(name), _) | (_, Value::Path(name)) => {
            Err(format!("there is no slider called `{name}`"))
        }
        _ => Err("this is not something to calculate with".into()),
    }
}

/// Applies `=`, `*=` and the like to a value.
pub(crate) fn assign(op: AssignOp, old: &Value, new: Value) -> Result<Value, String> {
    let op = match op {
        AssignOp::Set => return Ok(new),
        AssignOp::Add => BinaryOp::Add,
        AssignOp::Sub => BinaryOp::Sub,
        AssignOp::Mul => BinaryOp::Mul,
        AssignOp::Div => BinaryOp::Div,
    };
    combine(op, old, &new)
}
