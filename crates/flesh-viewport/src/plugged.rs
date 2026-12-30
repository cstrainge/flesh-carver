//! What a plugin can do to the creature, and what the app has to know about
//! plugins. How they run is not in here, see [`Plugs`].

use std::time::Duration;

use flesh_creature::{Called, Shoot};
use std::sync::Arc;

use flesh_kernel::{Brush, Recipe, Scar, Vec3};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Studio, Tool, studio::Place, tools::PlugTool};

/// Whatever runs plugins.
pub trait Plugs {
    /// All commands and tools of theirs.
    fn list(&self) -> Vec<Plugged>;
    /// Tells the plugin with this command or tool something.
    fn tell(&mut self, id: &str, what: &Value) -> Result<(), String>;
    /// Lets it work for at most this long. `None` if it is still at it.
    fn go_on(&mut self, id: &str, most: Duration, answer: Answer<'_>)
    -> Option<Result<(), String>>;
    /// How far it says it is.
    fn progress(&self, id: &str) -> Option<String>;
    fn stop(&mut self, id: &str);
    /// Gets it ready, because it is about to be needed.
    fn warm(&mut self, id: &str);
}

/// What a drag with a tool has to start on. Anywhere else it turns the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum On {
    #[default]
    Skin,
    /// A mark where two parts touch.
    Meeting,
    /// Anything that can be cut off.
    Part,
}

/// Does what a plugin asks for, or says why not.
pub type Answer<'a> = &'a mut dyn FnMut(&Value) -> Result<Value, String>;

/// A command or a tool of a plugin.
#[derive(Clone, Debug, PartialEq)]
pub struct Plugged {
    /// With the name of the plugin in front.
    pub id: String,
    pub label: String,
    pub more: String,
    pub words: String,
    /// The plugin and where it comes from.
    pub from: String,
    /// `None` for a command.
    pub tool: Option<PlugTool>,
    /// The tool of the program that it does the work of.
    pub drives: Option<Tool>,
    pub on: On,
    /// Whether it draws, so that it gets all of the way that the pointer takes, and starts with
    /// the press.
    pub draws: bool,
    /// The brushes that it does, if it drives a tool that has several.
    pub brushes: Vec<Brush>,
    pub dials: Vec<PlugDial>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlugDial {
    pub id: String,
    pub label: String,
    pub more: String,
    pub range: [f32; 2],
    pub value: f32,
    pub is_switch: bool,
}

impl Plugged {
    /// The dials as the plugin gets them.
    pub fn inputs(&self) -> Value {
        let input = |dial: &PlugDial| {
            let value = match dial.is_switch {
                true => json!(dial.value > 0.5),
                false => json!(dial.value),
            };
            (dial.id.clone(), value)
        };
        Value::Object(self.dials.iter().map(input).collect())
    }
}

/// What a plugin can ask of the creature on the table.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Ask {
    Touch {
        eye: Vec3,
        ray: Vec3,
    },
    Around {
        part: String,
        at: Vec3,
    },
    /// Where these rays meet the skin.
    Trace {
        eye: Vec3,
        rays: Vec<Vec3>,
    },
    /// What the skin is like at these places, as far around as `reach`.
    Skin {
        at: Vec<Vec3>,
        reach: f32,
    },
    /// Starts a stroke at a place.
    Stroke {
        brush: Said,
        width: f32,
        strength: f32,
        at: Vec3,
        /// The mask to paint instead of changing the shape.
        mask: Option<String>,
    },
    Dabs {
        dabs: Vec<Dab>,
    },
    Lift,
    EndStroke,
    Points,
    Size,
    Fat,
    SetFat {
        to: f32,
    },
    SetFatAt {
        spots: Vec<(String, f32)>,
    },
    Grow {
        from: String,
        toward: String,
        along: f32,
        tip: Vec3,
        radii: [f32; 2],
    },
}

/// What a brush is, in the words of the plugin.
#[derive(Deserialize)]
struct Said {
    name: String,
    formula: String,
    #[serde(default)]
    numbers: Vec<String>,
}

#[derive(Deserialize)]
struct Dab {
    at: Vec3,
    press: f32,
    #[serde(default)]
    numbers: Vec<f32>,
}

/// All that a plugin does until it is done, which is one step to undo.
pub struct Transaction {
    begun: crate::studio::Begun,
    /// The same for the creature's file.
    redo: Vec<String>,
}

impl Transaction {
    /// Where the creature was when it started.
    pub(crate) fn place(&self) -> Place {
        self.begun.place()
    }
}

const KEPT: &str = "Something else in the creature's file keeps this from changing.";

impl Studio {
    pub fn start_transaction(&mut self) -> Transaction {
        self.drop_joint();
        Transaction {
            begun: self.undo.begin(),
            redo: (self.document.as_mut()).map_or(Vec::new(), |document| document.take_redo()),
        }
    }

    /// Makes one step to undo of all since the start of it, or takes all of it back.
    pub fn end_transaction(&mut self, transaction: Transaction, keeps: bool) {
        self.sculpt_release();
        self.drop_joint();
        if keeps && self.place() != transaction.begun.place() {
            return self.undo.commit(transaction.begun);
        }
        self.roll_back(transaction.begun);
        if let Some(document) = &mut self.document {
            document.put_redo(transaction.redo);
        }
    }

    /// Does what a plugin asks.
    pub fn answer_plugin(&mut self, ask: &Value) -> Result<Value, String> {
        let ask = Ask::deserialize(ask).map_err(|error| error.to_string())?;
        Ok(match ask {
            Ask::Touch { eye, ray } => {
                let Some(at) = self.seen().raycast(eye, ray) else {
                    return Ok(Value::Null);
                };
                let weights = self.flesh().weights(at, 0.0);
                let most = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1));
                let Some((part, _)) = most else {
                    return Ok(Value::Null);
                };
                let bone = [part.posed.start(), part.posed.end()];
                json!({
                    "at": at,
                    "part": &*part.name,
                    "bone": bone,
                    "radii": part.posed.radii(),
                })
            }
            Ask::Around { part, at } => {
                let around = self.around(&part, at).ok_or("There is no such part.")?;
                let around = around.into_iter().map(|(joint, share)| {
                    let fat = self.armature().joint_at_rest(joint).fat;
                    json!({ "point": self.armature().name(joint), "share": share, "fat": fat })
                });
                around.collect()
            }
            Ask::Trace { eye, rays } => json!(self.meet(eye, &rays)),
            Ask::Skin { at, reach } => {
                let reach = reach.max(1e-4);
                at.iter().map(|at| self.skin_at(*at, reach)).collect()
            }
            Ask::Stroke {
                brush,
                width,
                strength,
                at,
                mask,
            } => {
                self.sculpt_release();
                let recipe = self.recipe(&brush)?;
                if recipe.paints() != mask.is_some() {
                    return Err("A brush with `cover` needs a mask, and only that one.".into());
                }
                let blank = Scar::own(
                    recipe,
                    width.clamp(1e-4, self.flesh().bounding_sphere().1),
                    strength,
                );
                // No paint sticks to eyes and teeth, so no mask gets made for them either.
                let is_bare = self.flesh().is_hard_at(at) && self.flesh().plate_at(at).is_none();
                if mask.is_some() && is_bare {
                    return Ok(json!(false));
                }
                let blank = match mask {
                    Some(mask) => match self.mask_for_plugin(&mask)? {
                        Some(mask) => blank.on_mask(mask),
                        None => return Ok(json!(false)),
                    },
                    None => blank,
                };
                json!(self.open_stroke(blank, at, [Vec3::Z, Vec3::X]))
            }
            Ask::Dabs { dabs } => {
                let dabs = dabs.into_iter().map(|dab| (dab.at, dab.press, dab.numbers));
                self.own_dabs(&dabs.collect::<Vec<_>>());
                Value::Null
            }
            Ask::Lift => {
                self.own_lift();
                Value::Null
            }
            Ask::EndStroke => {
                self.sculpt_release();
                Value::Null
            }
            Ask::Points => {
                let body = self.armature();
                let handles = self.handles().iter();
                let points = handles.map(|handle| {
                    let joint = handle.joint;
                    let at = body.joint_at_rest(joint);
                    let parent = body.parent_of(joint).map(|parent| body.name(parent));
                    json!({
                        "name": body.name(joint),
                        "parent": parent,
                        "at": at.position,
                        "radius": at.radius,
                    })
                });
                points.collect()
            }
            Ask::Size => json!(self.flesh().bounding_sphere().1),
            Ask::Fat => json!(self.fat()),
            Ask::SetFat { to } => self.set_fat(to).then_some(Value::Null).ok_or(KEPT)?,
            Ask::SetFatAt { spots } => {
                let find = |(name, fat): &(String, f32)| Some((self.armature().find(name)?, *fat));
                let spots: Option<Vec<_>> = spots.iter().map(find).collect();
                let spots = spots.ok_or("There is no such point.")?;
                self.set_fat_at(&spots).then_some(Value::Null).ok_or(KEPT)?
            }
            Ask::Grow {
                from,
                toward,
                along,
                tip,
                radii,
            } => {
                let body = self.armature();
                let place = |name: &str| Some(body.joint_at_rest(body.find(name)?).position);
                let start = place(&from).ok_or("There is no such point.")?;
                let end = place(&toward).ok_or("There is no such point.")?;
                let shoot = Shoot {
                    from: &from,
                    toward: Some((&toward, along)),
                    extend: false,
                    base: start.lerp(end, along),
                    through: &[],
                    tip,
                    radii,
                    softness: 0.5 * radii[0],
                    called: Called::Alone,
                };
                json!(self.grow_at(&shoot).ok_or("Nothing can grow there.")?)
            }
        })
    }
}

impl Studio {
    /// The recipe of a brush. If the creature has one of the same name that does something else, such
    /// as from an older version of the plugin, this one gets a number behind its name.
    fn recipe(&self, said: &Said) -> Result<Arc<Recipe>, String> {
        let names: Vec<_> = said.numbers.iter().map(String::as_str).collect();
        let make = |name: &str| Recipe::new(name, &said.formula, &names);
        let mut recipe = Arc::new(make(&said.name).map_err(|error| error.to_string())?);
        let known = |name: &str| {
            let mut all = self.strokes.iter().flatten().filter_map(Scar::recipe);
            all.find(|known| **known.name() == *name)
        };
        let mut count = 1;
        while let Some(known) = known(recipe.name()) {
            if *known == recipe {
                return Ok(known.clone());
            }
            count += 1;
            let name = format!("{}-{count}", said.name);
            recipe = Arc::new(make(&name).map_err(|error| error.to_string())?);
        }
        Ok(recipe)
    }

    /// What a plugin can know about the skin at a place.
    fn skin_at(&self, at: Vec3, reach: f32) -> Value {
        const AROUND: usize = 8;
        let flesh = self.flesh();
        let distance = |q: Vec3| flesh.distance(q).value;
        let step = 0.2 * reach;
        let along = |way: Vec3| distance(at + way * step) - distance(at - way * step);
        let out = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z));
        let out = out.normalize_or(Vec3::Y);
        let side = out.any_orthonormal_vector();
        let ahead = out.cross(side);
        // The way that it bends the least is the way that it runs.
        let around = std::array::from_fn::<_, AROUND, _>(|i| {
            let turn = i as f32 * std::f32::consts::TAU / AROUND as f32;
            let way = side * turn.cos() + ahead * turn.sin();
            (way, distance(at + way * reach))
        });
        let mean = around.iter().map(|(_, away)| away).sum::<f32>() / AROUND as f32;
        // The place itself may be a bit off the skin.
        let mean = mean - distance(at);
        let bend = |i: usize| around[i].1 + around[i + AROUND / 2].1;
        let runs = (0..AROUND / 2).min_by(|a, b| bend(*a).abs().total_cmp(&bend(*b).abs()));
        let weights = flesh.weights(at, 0.0);
        let bones = weights.iter().filter(|(part, _)| !part.is_muscle);
        let bone = bones
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(part, _)| part);
        let muscles = flesh.parts().iter().filter(|part| part.is_muscle);
        let muscles = muscles.map(|part| (part, part.posed.distance(at).value));
        let muscle = muscles.min_by(|a, b| a.1.total_cmp(&b.1));
        let muscle = muscle.filter(|(_, away)| *away < reach);
        json!({
            "at": at,
            "out": out,
            "hollow": -mean / reach,
            "runs": runs.map(|i| around[i].0),
            "part": bone.map(|part| &*part.name),
            "bone": bone.map(|part| [part.posed.start(), part.posed.end()]),
            "radii": bone.map(|part| part.posed.radii()),
            "muscle": muscle.map(|(part, _)| &*part.name),
            "deep": muscle.map(|(_, away)| away),
        })
    }
}
