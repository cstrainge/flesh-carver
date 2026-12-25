use crate::value::{Sliders, evaluate};
use crate::{Notice, Source};
use flesh_syntax::ast::{self, AssignOp, Assignment};

/// A creature with its bases and traits merged in, but nothing worked out yet.
#[derive(Debug, Default)]
pub struct Creature<'a> {
    sliders: Vec<Slider<'a>>,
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
    pub value: f64,
    pub range: [f64; 2],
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
        self.reactions
            .extend(layer.reactions().map(|r| (source.with(r.node()), r)));
        for scatter in layer.scatters() {
            let name = scatter.name().unwrap_or_default();
            let message = format!("`{name}` is a scatter, which cannot be drawn yet");
            self.notices
                .push(source.with(scatter.node()).notice(message));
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

    /// Every slider's value and limits. One without limits goes from nothing to
    /// twice its value.
    pub fn slider_settings(&self) -> Vec<SliderSetting> {
        let settings = self.work_out_sliders(&mut Vec::new()).into_iter();
        settings
            .map(|(name, value, limits)| SliderSetting {
                name: name.to_owned(),
                value,
                range: limits.unwrap_or(if value == 0.0 {
                    [0.0, 1.0]
                } else {
                    [value.min(0.0) * 2.0, value.max(0.0) * 2.0]
                }),
            })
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
