//! Scales and the like in the creature's file.

use flesh_kernel::{Hide, Vec3};

use super::{Called, Document, to_nearest};
use crate::body::{GRAIN, GRAIN_COLORS};

impl Document {
    /// Puts a hide on the creature, and returns its name. The one that it comes with does
    /// not matter. Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if that cannot be.
    pub fn add_hide(&mut self, hide: &Hide) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("hide", Called::Alone)?;
        let drag = self.start("");
        // What says nothing new is left out.
        let mut lines = lines(hide);
        let usual = self::lines(&Hide::default());
        lines.retain(|line| line.0 == "size" || !usual.contains(line));
        let added = self.add_block("hide", &name, &lines);
        let added = added.and_then(|_| self.hide(&name));
        if added.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        added.map(|_| name)
    }

    fn hide(&self, name: &str) -> Option<Hide> {
        let armature = self.build().armature?;
        let mut hides = armature.hides().iter();
        hides.find(|hide| &*hide.name == name).cloned()
    }

    /// Changes a hide to `hide`, which has the same name, as a move in a drag. Returns
    /// false if there is no such hide.
    pub fn set_hide(&mut self, hide: &Hide) -> bool {
        let Some(before) = self.hide(&hide.name) else {
            return false;
        };
        let before = lines(&before);
        let mut lines = lines(hide);
        lines.retain(|line| !before.contains(line));
        self.set_lines("hide", &hide.name, Some(lines))
    }

    /// Takes a hide off the creature, as a drag that can still be cancelled. Returns false
    /// if there is none by that name, or if it is inherited.
    pub fn delete_hide(&mut self, name: &str) -> bool {
        self.remove_part(name) && self.hide(name).is_none()
    }
}

/// Everything that there is to say about a hide.
fn lines(hide: &Hide) -> Vec<(&'static str, String)> {
    let mut zones = hide.zones;
    let three = |texts: [String; 3]| {
        if texts.iter().all(|text| *text == texts[0]) {
            texts[0].clone()
        } else {
            format!("({})", texts.join(", "))
        }
    };
    let mut lines = vec![("on", format!("[{}]", hide.on.join(", ")))];
    if let Some(mask) = &hide.mask {
        lines.push(("mask", format!("\"{mask}\"")));
    }
    for (property, _, field) in GRAIN {
        let texts = zones.each_mut().map(|zone| to_nearest(*field(zone), 1e4));
        lines.push((property, three(texts)));
    }
    for (property, field) in GRAIN_COLORS {
        let texts = zones.each_mut().map(|zone| color(*field(zone)));
        lines.push((property, three(texts)));
    }
    let [upper, under] = hide.edges.map(|edge| to_nearest(edge, 1e2));
    lines.push(("edges", format!("({upper}, {under})")));
    lines.push(("mark_size", to_nearest(hide.mark_size, 1e4)));
    lines.push(("bands", to_nearest(hide.bands, 1e2)));
    lines
}

/// A color as it is written, from one that is light.
fn color(light: Vec3) -> String {
    let [r, g, b] = light.to_array().map(|shade| {
        let shade = shade.clamp(0.0, 1.0);
        let shade = match shade <= 0.003_130_8 {
            true => 12.92 * shade,
            false => 1.055 * shade.powf(1.0 / 2.4) - 0.055,
        };
        (255.0 * shade).round() as u8
    });
    format!("#{r:02x}{g:02x}{b:02x}")
}
