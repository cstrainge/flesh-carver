//! What a plugin can do to the creature, and what the app has to know about
//! plugins. How they run is not in here, see [`Plugs`].

use std::time::Duration;

use flesh_creature::{Called, Shoot};
use flesh_kernel::Vec3;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Studio, Tool, tools::PlugTool};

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

/// All that a plugin does until it is done, which is one step to undo.
pub struct Transaction {
    edits: [usize; 2],
    undone: Vec<crate::studio::Undone>,
    /// The same for the creature's file.
    redo: Vec<String>,
}

impl Transaction {
    /// Where the creature was when it started.
    pub(crate) fn edits(&self) -> [usize; 2] {
        self.edits
    }
}

const KEPT: &str = "Something else in the creature's file keeps this from changing.";

impl Studio {
    pub fn start_transaction(&mut self) -> Transaction {
        self.drop_joint();
        Transaction {
            edits: self.edits(),
            undone: self.take_undone(),
            redo: (self.document.as_mut()).map_or(Vec::new(), |document| document.take_redo()),
        }
    }

    /// Makes one step to undo of all since the start of it, or takes all of it back.
    pub fn end_transaction(&mut self, transaction: Transaction, keeps: bool) {
        self.drop_joint();
        let from = transaction.edits;
        if self.edits() != from && keeps {
            return self.bundle_edits(from);
        }
        while self.edits() != from && self.can_undo() {
            self.undo();
        }
        self.put_undone(transaction.undone);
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
