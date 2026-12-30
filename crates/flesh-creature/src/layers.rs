use crate::value::{Sliders, Value, evaluate};
use crate::{Notice, Source};
use flesh_syntax::ast::{self, AssignOp, Assignment};
use flesh_syntax::{Node, Unit};

/// A creature with its bases and traits merged in, but nothing worked out yet.
#[derive(Debug, Default)]
pub struct Creature<'a> {
    sliders: Vec<Slider<'a>>,
    pub(crate) reshapers: Vec<Reshaper<'a>>,
    /// How many times larger the real creature is.
    pub(crate) scale: Option<Source<'a>>,
    /// What the artist sees its size in.
    pub(crate) unit: Option<Unit>,
    /// The body of the creature that is open for editing. The numbers that it sets itself
    /// are as its sliders have made them already.
    pub(crate) settled: Option<Node<'a>>,
    pub(crate) parts: Vec<Part<'a>>,
    pub(crate) reactions: Vec<(Source<'a>, Assignment<'a>)>,
    pub(crate) notices: Vec<Notice>,
}

/// A parameter the artist can slide.
#[derive(Debug)]
pub struct Slider<'a> {
    name: &'a str,
    default: Source<'a>,
    bounds: Option<(Source<'a>, Source<'a>)>,
    /// Where the artist has put it, if they have moved it.
    set: Option<f64>,
}

impl<'a> Slider<'a> {
    pub fn name(&self) -> &'a str {
        self.name
    }
}

/// Where a slider stands and how far it goes.
#[derive(Debug, Clone, PartialEq)]
pub struct SliderSetting {
    pub name: String,
    /// What the artist calls it.
    pub label: String,
    /// The title that it goes under, if it has one.
    pub group: Option<String>,
    pub value: f64,
    pub range: [f64; 2],
    /// Whether it reshapes parts, and does nothing at 0.
    pub reshapes: bool,
    /// If it is an edit layer, how that is set.
    pub layer: Option<EditLayer>,
    /// Whether it does nothing and no part is on it. Strokes may still be.
    pub is_empty: bool,
}

/// An edit layer is a slider that the artist works on like a layer in a painting program:
/// they pick it, change the creature, and can hide all of that again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EditLayer {
    pub is_hidden: bool,
    pub is_locked: bool,
}

impl SliderSetting {
    /// How much of what it does shows. That is nothing for a hidden layer.
    pub fn shows(&self) -> f64 {
        match self.layer {
            Some(layer) if layer.is_hidden => 0.0,
            _ => self.value,
        }
    }
}

/// A slider in `sliders`, which reshapes parts as far as it is moved.
#[derive(Debug)]
pub(crate) struct Reshaper<'a> {
    pub name: &'a str,
    pub label: Option<&'a str>,
    pub group: Option<&'a str>,
    pub value: Option<Source<'a>>,
    pub range: Option<Source<'a>>,
    /// Where the artist has put it, if they have moved it.
    pub set: Option<f64>,
    pub is_layer: bool,
    pub state: EditLayer,
    /// What it does when it is at 1.
    pub lines: Vec<(Source<'a>, Assignment<'a>)>,
}

/// A primitive, and what each layer did to its properties.
#[derive(Debug)]
pub(crate) struct Part<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub source: Source<'a>,
    pub properties: Vec<Property<'a>>,
}

#[derive(Debug)]
pub(crate) struct Property<'a> {
    pub name: &'a str,
    /// A value that was set, then the adjustments made to it.
    pub steps: Vec<(AssignOp, Source<'a>)>,
}

impl<'a> Creature<'a> {
    pub fn sliders(&self) -> &[Slider<'a>] {
        &self.sliders
    }

    /// Moves a slider. It stops at its bounds. Returns whether it exists.
    pub fn set_slider(&mut self, name: &str, value: f64) -> bool {
        if let Some(slider) = self.reshapers.iter_mut().find(|s| s.name == name) {
            slider.set = Some(value);
            return true;
        }
        let slider = self.sliders.iter_mut().find(|s| s.name == name);
        let found = slider.is_some();
        if let Some(slider) = slider {
            slider.set = Some(value);
        }
        found
    }

    /// Puts another layer on top, apart from its adjustments to primitives.
    pub(crate) fn set(&mut self, source: Source<'a>, layer: ast::Creature<'a>) {
        for param in layer.params() {
            let (Some(name), Some(default)) = (param.name(), param.default()) else {
                continue;
            };
            let default = source.with(default);
            let bounds = param
                .bounds()
                .map(|(low, high)| (source.with(low), source.with(high)));
            match self.sliders.iter_mut().find(|s| s.name == name) {
                Some(old) => {
                    old.default = default;
                    old.bounds = bounds.or(old.bounds);
                }
                None => self.sliders.push(Slider {
                    name,
                    default,
                    bounds,
                    set: None,
                }),
            }
        }
        for primitive in layer.primitives() {
            self.set_primitive(source.with(primitive.node()), primitive);
        }
        for line in layer.size() {
            self.set_size(source, line);
        }
        for slider in layer.sliders() {
            self.set_reshaper(source, slider);
        }
        self.reactions
            .extend(layer.reactions().map(|r| (source.with(r.node()), r)));
        for scatter in layer.scatters() {
            let name = scatter.name().unwrap_or_default();
            let message = format!("`{name}` is a scatter, which cannot be drawn yet");
            self.notices
                .push(source.with(scatter.node()).notice(message));
        }
    }

    fn set_size(&mut self, source: Source<'a>, line: Assignment<'a>) {
        let (Some(target), Some(value)) = (line.target(), line.value()) else {
            return;
        };
        let value = source.with(value);
        match (target.expr(), line.op(), value.node.expr()) {
            (Some(ast::Expr::Name("scale")), Some(AssignOp::Set), _) => self.scale = Some(value),
            (Some(ast::Expr::Name("unit")), Some(AssignOp::Set), Some(ast::Expr::Str(name)))
                if let Some(unit) = Unit::from_name(name) =>
            {
                self.unit = Some(unit);
            }
            _ => self.notices.push(source.with(line.node()).notice(
                "a size has a `scale` and a `unit`, which is \"mm\", \"cm\", \"m\", \"in\" or \"ft\"",
            )),
        }
    }

    /// How many times larger the real creature is than its numbers.
    pub fn scale(&self) -> f64 {
        let sliders = self.slider_values(&mut Vec::new());
        let scale = self.scale.and_then(|scale| evaluate(scale, &sliders).ok());
        let scale = scale.and_then(|scale| scale.number());
        // Nothing real is larger or smaller than that, and it has to stay a number.
        scale
            .filter(|scale| *scale > 0.0)
            .map_or(1.0, |scale| scale.clamp(1e-6, 1e6))
    }

    /// What the artist picked to see its size in.
    pub fn unit(&self) -> Option<Unit> {
        self.unit
    }

    /// Adds a slider, or changes one that is there.
    fn set_reshaper(&mut self, source: Source<'a>, layer: ast::Slider<'a>) {
        let Some(name) = layer.name() else {
            return;
        };
        let at = self.reshapers.iter().position(|r| r.name == name);
        let at = at.unwrap_or_else(|| {
            self.reshapers.push(Reshaper {
                name,
                label: None,
                group: None,
                value: None,
                range: None,
                set: None,
                is_layer: false,
                state: EditLayer::default(),
                lines: Vec::new(),
            });
            self.reshapers.len() - 1
        });
        let slider = &mut self.reshapers[at];
        for line in layer.lines() {
            let (Some(target), Some(op), Some(value)) = (line.target(), line.op(), line.value())
            else {
                continue;
            };
            let value = source.with(value);
            let text = match value.node.expr() {
                Some(ast::Expr::Str(text)) => Some(text),
                _ => None,
            };
            let mut fail = |message: &str| self.notices.push(value.notice(message));
            match (target.expr(), op) {
                (Some(ast::Expr::Name("value")), AssignOp::Set) => slider.value = Some(value),
                (Some(ast::Expr::Name("range")), AssignOp::Set) => slider.range = Some(value),
                (Some(ast::Expr::Name(what @ ("label" | "group"))), AssignOp::Set) => match text {
                    Some(text) if what == "label" => slider.label = Some(text),
                    Some(text) => slider.group = Some(text),
                    None => fail("this needs a text in quotes"),
                },
                // The limbs that the layer for copies is about.
                (Some(ast::Expr::Name("onto")), AssignOp::Set) => {}
                (Some(ast::Expr::Name(what @ ("layer" | "hidden" | "locked"))), AssignOp::Set) => {
                    match value.node.expr() {
                        Some(ast::Expr::Bool(is_on)) => match what {
                            "layer" => slider.is_layer = is_on,
                            "hidden" => slider.state.is_hidden = is_on,
                            _ => slider.state.is_locked = is_on,
                        },
                        _ => fail("this is either true or false"),
                    }
                }
                (Some(ast::Expr::Field { .. }), op) if op != AssignOp::Set => {
                    let target = target.text();
                    // A creature can say what the slider of its base does instead.
                    slider.lines.retain(|(from, old)| {
                        from.node.is_within(layer.node())
                            || old.target().is_none_or(|old| old.text() != target)
                    });
                    slider.lines.push((source.with(line.node()), line));
                }
                _ => fail("a slider can only do things like `arm.radius *= 1.2`"),
            }
        }
    }

    /// Applies the adjustments of a trait whose values are already in place.
    pub(crate) fn adjust(&mut self, source: Source<'a>, layer: ast::Creature<'a>) {
        for primitive in layer.primitives() {
            self.adjust_primitive(source.with(primitive.node()), primitive);
        }
    }

    /// Adds a part, or sets the properties of one that is there.
    fn set_primitive(&mut self, source: Source<'a>, layer: ast::Primitive<'a>) {
        let (Some(kind), Some(name)) = (layer.kind(), layer.name()) else {
            return;
        };
        let mut steps = steps(source, layer)
            .filter(|s| s.op == AssignOp::Set)
            .peekable();
        // A block that only adjusts must not add a part the creature lacks.
        if steps.peek().is_none() && layer.properties().next().is_some() {
            return;
        }
        let part = match self.parts.iter().position(|p| p.name == name) {
            Some(i) if self.parts[i].kind == kind => &mut self.parts[i],
            existing => {
                if let Some(i) = existing {
                    let old = self.parts.remove(i);
                    let message = format!("this {kind} replaces the {} called `{name}`", old.kind);
                    self.notices.push(source.notice(message));
                }
                self.parts.push(Part {
                    kind,
                    name,
                    source,
                    properties: Vec::new(),
                });
                self.parts.last_mut().expect("just added")
            }
        };
        for step in steps {
            let value = vec![(step.op, step.value)];
            match part.properties.iter_mut().find(|p| p.name == step.property) {
                Some(old) => old.steps = value,
                None => part.properties.push(Property {
                    name: step.property,
                    steps: value,
                }),
            }
        }
    }

    /// Applies `*=` and the like. Those with nothing to adjust are ignored, so
    /// that any trait fits any creature.
    fn adjust_primitive(&mut self, source: Source<'a>, layer: ast::Primitive<'a>) {
        let (Some(kind), Some(name)) = (layer.kind(), layer.name()) else {
            return;
        };
        let mut part = self
            .parts
            .iter_mut()
            .find(|p| p.name == name && p.kind == kind);
        for step in steps(source, layer).filter(|s| s.op != AssignOp::Set) {
            let properties = part.iter_mut().flat_map(|p| &mut p.properties);
            match properties.into_iter().find(|p| p.name == step.property) {
                Some(property) => property.steps.push((step.op, step.value)),
                None => self.notices.push(step.value.notice(format!(
                    "there is no {kind} `{name}` with a `{}` to adjust, so this is ignored",
                    step.property
                ))),
            }
        }
    }

    /// Where every slider stands. A default may use the sliders before it.
    pub(crate) fn slider_values(&self, notices: &mut Vec<Notice>) -> Sliders<'a> {
        let settings = self.work_out_sliders(notices).into_iter();
        settings.map(|(name, value, _)| (name, value)).collect()
    }

    /// Those of the sliders that reshape parts.
    fn reshaper_settings(&self) -> impl Iterator<Item = SliderSetting> {
        let positions = self.reshaper_values(&mut Vec::new());
        let settings = self.reshapers.iter().zip(positions);
        settings.map(|(slider, (value, range))| SliderSetting {
            name: slider.name.to_owned(),
            label: slider
                .label
                .map_or_else(|| spoken(slider.name), str::to_owned),
            group: slider.group.map(str::to_owned),
            layer: slider.is_layer.then_some(slider.state),
            reshapes: true,
            is_empty: slider.lines.is_empty() && !self.has_part_on(slider.name),
            value,
            range,
        })
    }

    /// Where each slider that reshapes parts stands, and its limits.
    pub(crate) fn reshaper_values(&self, notices: &mut Vec<Notice>) -> Vec<(f64, [f64; 2])> {
        let sliders = self.slider_values(&mut Vec::new());
        let mut positions = Vec::new();
        for slider in &self.reshapers {
            let mut work_out = |source: Option<Source<'a>>| {
                let result = evaluate(source?, &sliders);
                result.map_err(|notice| notices.push(notice)).ok()
            };
            let value = work_out(slider.value).and_then(|value| value.number());
            let value = slider.set.or(value);
            let range = match work_out(slider.range) {
                Some(Value::List(ends)) => match &ends[..] {
                    [low, high] => low.number().zip(high.number()),
                    _ => None,
                },
                _ => None,
            };
            let (a, b) = range.unwrap_or((-1.0, 1.0));
            let [low, high] = [a.min(b), a.max(b)];
            positions.push((value.unwrap_or(0.0).clamp(low, high), [low, high]));
        }
        positions
    }

    /// Every slider's value and limits. One without limits goes from nothing to
    /// twice its value.
    pub fn slider_settings(&self) -> Vec<SliderSetting> {
        let settings = self.work_out_sliders(&mut Vec::new()).into_iter();
        settings
            .map(|(name, value, limits)| SliderSetting {
                name: name.to_owned(),
                label: spoken(name),
                group: None,
                layer: None,
                reshapes: false,
                is_empty: false,
                value,
                range: limits.unwrap_or(if value == 0.0 {
                    [0.0, 1.0]
                } else {
                    [value.min(0.0) * 2.0, value.max(0.0) * 2.0]
                }),
            })
            .chain(self.reshaper_settings())
            .collect()
    }

    fn work_out_sliders(&self, notices: &mut Vec<Notice>) -> Vec<(&'a str, f64, Option<[f64; 2]>)> {
        let mut values = Sliders::new();
        let mut settings = Vec::new();
        for slider in &self.sliders {
            let mut number = |source: Source<'a>| {
                let result = evaluate(source, &values).and_then(|v| {
                    v.number()
                        .ok_or_else(|| source.notice("a slider needs a number"))
                });
                result.map_err(|notice| notices.push(notice)).ok()
            };
            let Some(mut value) = slider.set.or_else(|| number(slider.default)) else {
                continue;
            };
            let mut limits = None;
            if let Some((low, high)) = slider.bounds
                && let (Some(low), Some(high)) = (number(low), number(high))
            {
                let [low, high] = [low.min(high), high.max(low)];
                value = value.max(low).min(high);
                limits = Some([low, high]);
            }
            values.insert(slider.name, value);
            settings.push((slider.name, value, limits));
        }
        settings
    }
}

/// `spine_hunch` is "Spine hunch".
fn spoken(name: &str) -> String {
    let mut letters = name.trim_matches('_').chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    let rest = letters.map(|c| if c == '_' { ' ' } else { c });
    first.chain(rest).collect()
}

/// One line of a primitive's block.
struct Step<'a> {
    property: &'a str,
    op: AssignOp,
    value: Source<'a>,
}

fn steps<'a>(source: Source<'a>, layer: ast::Primitive<'a>) -> impl Iterator<Item = Step<'a>> {
    layer.properties().filter_map(move |line| {
        let Some(ast::Expr::Name(property)) = line.target()?.expr() else {
            return None;
        };
        Some(Step {
            property,
            op: line.op()?,
            value: source.with(line.value()?),
        })
    })
}
