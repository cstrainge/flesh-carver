//! What a plugin says about itself, in its `plugin.json`. It can be read without running any
//! of its code.

use std::{collections::BTreeMap, fs, path::Path};

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The oldest Flesh Carver that it works with.
    pub app: String,
    /// The file with its code.
    #[serde(default = "main")]
    pub main: String,
    /// Other plugins that it uses code from, and which versions.
    #[serde(default)]
    pub needs: BTreeMap<String, String>,
    /// What outside of the creature it may ask for, and why.
    #[serde(default)]
    pub may: BTreeMap<String, String>,
    #[serde(default)]
    pub commands: Vec<Offer>,
    #[serde(default)]
    pub tools: Vec<Offer>,
}

fn main() -> String {
    "main.ts".into()
}

/// A command or a tool.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub id: String,
    pub label: String,
    /// What it does, in a sentence.
    pub more: String,
    /// What else someone may call it.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The menu it belongs in.
    #[serde(default)]
    pub menu: Option<String>,
    #[serde(default)]
    pub inputs: Vec<Input>,
    /// The tool of the program that this one does the work of. It looks like that one then.
    #[serde(default)]
    pub drives: Option<String>,
    /// If that tool has several brushes, those that it does. The program does the others.
    #[serde(default)]
    pub brushes: Vec<String>,
    /// What a drag with a tool has to start on. Anywhere else it turns the view.
    #[serde(default)]
    pub on: Option<String>,
    /// Whether it draws. It starts with the press then, and gets all of the way that the pointer
    /// takes.
    #[serde(default)]
    pub draws: bool,
    /// Only for a tool that does not drive one of the program.
    #[serde(default)]
    pub look: Option<Look>,
}

/// How a tool looks, and where it belongs. The window knows the names of the tabs, the marks
/// and the layers.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    pub tab: String,
    #[serde(default)]
    pub key: Option<char>,
    /// The file with its help card.
    pub help: String,
    /// Lines on a square of 24 by 24, with y down.
    #[serde(default)]
    pub lines: Vec<Vec<[f32; 2]>>,
    #[serde(default)]
    pub dots: Vec<[f32; 2]>,
    /// The marks on the joints while it is in hand.
    #[serde(default)]
    pub markers: Option<String>,
    /// The deepest layer that it works on.
    #[serde(default)]
    pub depth: Option<String>,
}

/// Something to set before it runs: a line in the panel, and an option on the command line.
#[derive(Clone, Debug, Deserialize)]
pub struct Input {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub more: String,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Kind {
    Number {
        range: [f64; 2],
        value: f64,
    },
    Switch {
        value: bool,
    },
    /// The person picks it, which is the permission to read it.
    File,
    /// The same for writing into a folder.
    Folder,
}

impl Manifest {
    pub fn read(folder: &Path) -> Result<Self, String> {
        let path = folder.join("plugin.json");
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

impl Offer {
    /// What the inputs are before anyone touches them.
    pub fn defaults(&self) -> BTreeMap<String, Value> {
        let value = |input: &Input| {
            let value = match &input.kind {
                Kind::Number { value, .. } => Value::from(*value),
                Kind::Switch { value } => Value::from(*value),
                Kind::File | Kind::Folder => return None,
            };
            Some((input.id.clone(), value))
        };
        self.inputs.iter().filter_map(value).collect()
    }

    /// What `--help` says about it.
    pub fn usage(&self, plugin: &Manifest) -> String {
        let mut text = format!(
            "Usage: flesh-carver run {}.{} CREATURE.flesh [options]\n\n{}\nFrom the plugin {} {}.\n",
            plugin.id, self.id, self.more, plugin.name, plugin.version
        );
        for input in &self.inputs {
            let (what, more) = match &input.kind {
                Kind::Number {
                    range: [a, b],
                    value,
                } => ("N", format!(" From {a} to {b}, {value} unless you say.")),
                Kind::Switch { value } => ("yes|no", format!(" {value} unless you say.")),
                Kind::File => ("FILE", " It may read this file.".into()),
                Kind::Folder => ("FOLDER", " It may write into this folder.".into()),
            };
            let flag = format!("--{} {what}", input.id);
            text += &format!("\n  {flag:<18} {}.{more}", input.label);
        }
        text
    }
}
