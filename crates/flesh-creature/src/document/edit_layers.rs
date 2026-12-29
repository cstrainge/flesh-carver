//! Edit layers: sliders that the artist works on like layers in a painting program.
//!
//! While one is in hand, whatever is reshaped goes into it when the drag ends, and the rest of
//! the file stays as it was. What a slider cannot do, such as a new part, goes on the plain
//! creature instead, and [`take_astray`](Document::take_astray) tells of that.
//!
//! A new part stays among the others, with a line such as `edit = edits_1`. While that layer
//! is hidden, [`shown`](Document::shown) leaves out the part and all that sits on it. The part
//! itself is still there, so whatever other layers, strokes and poses do to it comes back
//! with it.

use flesh_kernel::Vec3;
use flesh_syntax::ast::Expr;
use flesh_syntax::{Edit, Tree};

use super::sliders::{Settled, quotable, target};
use super::{Document, SliderSetting, last_line};
use crate::body::{ON_LAYER, is_limb};
use crate::library::creatures;
use crate::reshape::{Changes, Difference, Mismatch, difference_at};
use crate::{EditLayer, Library};

/// What shows less than this cannot be worked on, because the slightest change to it would
/// have to be huge.
const FAINT: f64 = 0.02;

/// Where a change goes.
enum Way {
    /// The layer does this from now on.
    Layer(Vec<String>),
    /// These parts are new and go on the layer. The rest stays as it is.
    Parts(Vec<String>),
    /// It has to go on the plain creature, for this reason.
    Plain(String),
    /// Nothing got another shape.
    Elsewhere,
}

impl Document {
    /// The edit layers, the lowest first.
    pub fn edit_layers(&self) -> Vec<SliderSetting> {
        let settings = self.slider_settings().into_iter();
        settings.filter(|slider| slider.layer.is_some()).collect()
    }

    fn edit_layer(&self, name: &str) -> Option<SliderSetting> {
        let mut layers = self.edit_layers().into_iter();
        layers.find(|layer| layer.name == name)
    }

    /// The layer that all changes go into, if it is not the plain creature.
    pub fn layer_in_hand(&self) -> Option<SliderSetting> {
        self.edit_layer(self.in_hand.as_ref()?)
    }

    /// Changes go into this layer from now on, or into the plain creature. Returns false if
    /// there is no such layer in this file.
    pub fn pick_layer(&mut self, name: Option<&str>) -> bool {
        let is_there =
            name.is_none_or(|name| self.is_own_slider(name) && self.edit_layer(name).is_some());
        if is_there {
            self.in_hand = name.map(str::to_owned);
        }
        is_there
    }

    /// Why a layer cannot be worked on, if it cannot.
    pub fn why_not_on(layer: &SliderSetting) -> Option<String> {
        let label = &layer.label;
        let state = layer.layer.unwrap_or_default();
        if state.is_locked {
            Some(format!("{label} is locked"))
        } else if state.is_hidden {
            Some(format!("{label} is hidden"))
        } else if layer.value < FAINT {
            Some(format!("{label} is at no strength"))
        } else {
            None
        }
    }

    /// What was meant for the layer in hand and went on the plain creature instead, and why.
    /// This tells of it once.
    pub fn take_astray(&mut self) -> Option<String> {
        self.astray.take()
    }

    /// Adds an empty layer on top and returns its name. Finish with
    /// [`release`](Self::release).
    pub fn add_layer(&mut self, label: &str) -> Option<String> {
        let label = quotable(label);
        let name = self.free_slider_name(&label);
        let mut lines = vec![format!("label = \"{label}\"")];
        lines.extend(["layer = true", "value = 1", "range = [0, 1]"].map(str::to_owned));
        self.edit_file(|document| document.with_slider(&name, &lines))
            .then_some(name)
    }

    /// Adds a layer above all others that does the same as this one, and returns its name.
    /// Finish with [`release`](Self::release).
    pub fn copy_layer(&mut self, name: &str) -> Option<String> {
        let label = quotable(&format!("{} copy", self.edit_layer(name)?.label));
        let new = self.free_slider_name(&label);
        let is_done = self.edit_file(|document| {
            let mut lines = vec![format!("label = \"{label}\"")];
            let own = document.parts_on_layer(name);
            let mut does = document.lines_of(name, |own| own != "label")?;
            // The parts themselves are not there twice, so nothing may be done to them twice.
            does.retain(|line| !own.iter().any(|part| is_about(line, part)));
            lines.extend(does);
            document.with_slider(&new, &lines)
        });
        is_done.then_some(new)
    }

    /// Hides or shows a layer, or locks it or not. Finish with [`release`](Self::release).
    pub fn set_layer(&mut self, name: &str, state: EditLayer) -> bool {
        if self.edit_layer(name).is_none() {
            return false;
        }
        let states = [("hidden", state.is_hidden), ("locked", state.is_locked)];
        self.edit_file(|document| {
            let mut lines = document.lines_of(name, |own| own != "hidden" && own != "locked")?;
            let on = states.iter().filter(|(_, is_on)| *is_on);
            let on: Vec<_> = on.map(|(what, _)| format!("{what} = true")).collect();
            let at = lines.iter().take_while(|line| is_setting(line)).count();
            lines.splice(at..at, on);
            document.with_lines(name, &lines)
        })
    }

    /// Makes a layer of a slider, or a slider of a layer. Finish with
    /// [`release`](Self::release).
    pub fn turn_layer(&mut self, name: &str, is_layer: bool) -> bool {
        let settings = self.slider_settings().into_iter();
        let Some(old) = settings.into_iter().find(|slider| slider.name == name) else {
            return false;
        };
        if !self.is_own_slider(name) || old.layer.is_some() == is_layer {
            return false;
        }
        self.edit_file(|document| {
            let keeps =
                |own: &str| !matches!(own, "layer" | "hidden" | "locked" | "range" | "value");
            let rest = document.lines_of(name, keeps)?;
            let at = rest.iter().take_while(|line| is_setting(line)).count();
            let (value, range) = match is_layer {
                // A layer cannot do the opposite of what it does.
                true => (old.value.clamp(0.0, 1.0), "range = [0, 1]"),
                false => (old.shows(), "range = [-1, 1]"),
            };
            let mut lines = rest[..at].to_vec();
            lines.extend(is_layer.then(|| "layer = true".to_owned()));
            lines.push(format!("value = {}", crate::reshape::short(value)));
            lines.push(range.to_owned());
            lines.extend_from_slice(&rest[at..]);
            let tree = document.with_lines(name, &lines)?;
            // A slider has no parts, so they are the creature's own from now on.
            document.with_parts_on(tree, name, None)
        })
    }

    /// The layer right under this one that it can be merged into.
    ///
    /// # Errors
    ///
    /// With why it cannot be.
    pub fn below_layer(&self, name: &str) -> Result<SliderSetting, String> {
        let layers = self.edit_layers();
        let at = layers.iter().position(|layer| layer.name == name);
        let at = at.ok_or("There is no such layer.")?;
        let Some(under) = at.checked_sub(1).map(|i| &layers[i]) else {
            return Err("There is no layer under this one.".to_owned());
        };
        let both = [&layers[at], under];
        if let Some(why) = both.iter().find_map(|layer| {
            let state = layer.layer.unwrap_or_default();
            (state.is_hidden || state.is_locked).then(|| Self::why_not_on(layer))?
        }) {
            return Err(format!("{why}, so it can't be merged."));
        }
        if both.iter().any(|layer| !self.is_own_slider(&layer.name)) {
            return Err("One of them comes from another creature.".to_owned());
        }
        if (both[0].value - both[1].value).abs() > 1e-6 {
            return Err(format!(
                "Set {} and {} to the same strength first.",
                both[0].label, both[1].label
            ));
        }
        Ok(under.clone())
    }

    /// Puts all that a layer does into the one below it and takes it out. Its strokes have to
    /// go to that one too. Finish with [`release`](Self::release).
    pub fn merge_layer(&mut self, name: &str) -> Result<SliderSetting, String> {
        let under = self.below_layer(name)?;
        let is_done = self.edit_file(|document| {
            // Both do what they do with the same strength, so that simply adds up.
            let mut lines = document.lines_of(&under.name, |_| true)?;
            let upper = document.lines_of(name, |_| true)?;
            lines.extend(upper.into_iter().filter(|line| !is_setting(line)));
            let both = document.with_lines(&under.name, &lines)?;
            let view = creatures(&both).find(|c| c.name() == Some(&document.name))?;
            let own = view.sliders().filter(|own| own.name() == Some(name));
            let edits = own.map(|own| Edit::remove(own.node())).collect();
            let both = both.apply(edits).ok()?;
            document.with_parts_on(both, name, Some(&under.name))
        });
        match is_done {
            true => Ok(under),
            false => Err("These can't be merged.".to_owned()),
        }
    }

    /// The lines of a slider in this file, apart from settings that `keeps` says no to.
    fn lines_of(&self, slider: &str, keeps: impl Fn(&str) -> bool) -> Option<Vec<String>> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name))?;
        let own = view.sliders().filter(|own| own.name() == Some(slider));
        let lines = own.last()?.lines().filter(|line| match target(*line) {
            Some(Expr::Name(name)) => keeps(name),
            _ => true,
        });
        Some(lines.map(|line| line.node().text().to_owned()).collect())
    }

    fn with_slider(&self, name: &str, lines: &[String]) -> Option<Tree> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name))?;
        self.tree()
            .apply(vec![Edit::add_slider(view, name, lines)?])
            .ok()
    }

    fn with_lines(&self, name: &str, lines: &[String]) -> Option<Tree> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name))?;
        let own = view
            .sliders()
            .filter(|own| own.name() == Some(name))
            .last()?;
        self.tree()
            .apply(vec![Edit::rewrite_slider(own, lines)?])
            .ok()
    }

    /// The file with what has changed since `before` in the layer in hand. `None` if that
    /// stays on the plain creature.
    pub(super) fn put_on_layer(&mut self, before: &Tree) -> Option<Tree> {
        if self.shaping.is_some() {
            return None;
        }
        let layer = self.layer_in_hand()?;
        let now = self.file();
        if self.slider_texts(before) != self.slider_texts(&now) {
            // That was about the layers and sliders themselves.
            return None;
        }
        match self.way_into(&layer, before, &now) {
            Way::Layer(lines) => {
                let table = self.set_tree(before.clone());
                let mut all = self.lines_of(&layer.name, |_| true).unwrap_or_default();
                all.retain(|line| is_setting(line));
                all.extend(lines);
                let file = self.with_lines(&layer.name, &all);
                self.set_tree(table);
                file
            }
            Way::Parts(parts) => {
                parts.iter().try_fold(now, |tree, part| {
                    let view = creatures(&tree).find(|c| c.name() == Some(&self.name))?;
                    let block = view
                        .primitives()
                        .filter(|p| p.name() == Some(part))
                        .last()?;
                    if last_line(block, ON_LAYER).is_some() {
                        // The twin of a part on another layer stays with that one.
                        return Some(tree);
                    }
                    let line = format!("{ON_LAYER} = {}", layer.name);
                    let edit = Edit::add_line(block.node(), &line)?;
                    tree.apply(vec![edit]).ok()
                })
            }
            Way::Plain(why) => {
                self.astray = Some(why);
                None
            }
            Way::Elsewhere => None,
        }
    }

    /// Puts a file on the table, where a layer has just taken what the hand did. If anything
    /// would not be where the hand has left it, everything stays as it is, and the plain creature
    /// gets that instead.
    pub(super) fn try_on_table(&mut self, file: Tree) -> bool {
        let points = |document: &Self| -> Vec<_> {
            let points = document.body().points.iter();
            points.map(|p| (p.joint.clone(), p.position)).collect()
        };
        let old = points(self);
        let table = (self.tree().clone(), self.settled.clone());
        self.put_on_table(file);
        let new = points(self);
        let size = old.iter().map(|(_, at)| at.distance(old[0].1));
        let slack = 2e-3 * size.fold(0.1, f32::max);
        let is_kept = |((a, there), (b, now)): (&(String, Vec3), &(String, Vec3))| {
            a == b && there.distance(*now) <= slack
        };
        let is_done = old.len() == new.len() && old.iter().zip(&new).all(is_kept);
        if !is_done {
            self.set_tree(table.0);
            self.settled = table.1;
            let label = self.layer_in_hand().map(|layer| layer.label);
            let label = label.unwrap_or_else(|| "The edit layer".to_owned());
            self.astray = Some(format!("{label} can't take something this extreme"));
        }
        is_done
    }

    fn way_into(&mut self, layer: &SliderSetting, before: &Tree, now: &Tree) -> Way {
        let own = self.parts_on_layer(&layer.name);
        let [old, new] = [before, now].map(|tree| self.blocks_of(tree));
        let is_same = |a: &[(String, String)], (name, text): &(String, String)| {
            a.iter().any(|(other, own)| other == name && own == text)
        };
        let mut touched = old.iter().filter(|block| !is_same(&new, block));
        let mut touched_now = new.iter().filter(|block| !is_same(&old, block));
        let is_own = |(name, _): &(String, String)| own.contains(name);
        let is_touched = old != new;
        if is_touched && touched.all(is_own) && touched_now.all(is_own) {
            // They hide with the layer, and so does all that is done to them.
            return Way::Elsewhere;
        }
        let is_new = |(name, _): &&(String, String)| !old.iter().any(|(other, _)| other == name);
        let added: Vec<String> = new.iter().filter(is_new).map(|(n, _)| n.clone()).collect();
        if !added.is_empty() {
            return self.way_for_parts(layer, before, now, added);
        }
        let done = self.between(before, now, None, 1.0);
        match done {
            Ok(done) if done.lines.is_empty() && done.left_out.is_empty() => return Way::Elsewhere,
            Ok(done) if !done.left_out.is_empty() => {
                let what = done.left_out.join(", ");
                return Way::Plain(format!("An edit layer can't change {what}"));
            }
            Ok(_) => {}
            Err(why) => {
                return Way::Plain(match why {
                    Mismatch::Gone(_) => "An edit layer can't take parts off yet".to_owned(),
                    _ => "An edit layer can't add joints to other parts or take them out yet"
                        .to_owned(),
                });
            }
        }
        if let Some(why) = Self::why_not_on(layer) {
            return Way::Plain(why);
        }
        // From the creature without this layer to how it looks now, all of it is the layer's.
        let table = (self.tree().clone(), self.settled.clone());
        self.set_tree(before.clone());
        let from = self.without_slider(&layer.name);
        self.set_tree(table.0.clone());
        let to = self.without_slider(&layer.name).map(|tree| {
            self.set_tree(tree);
            self.settled = Settled::new();
            self.file()
        });
        self.set_tree(table.0);
        self.settled = table.1;
        let whole = from.zip(to);
        let whole = whole.map(|(from, to)| self.between(&from, &to, Some(before), layer.value));
        match whole {
            Some(Ok(done)) if done.left_out.is_empty() && !done.is_extreme => {
                Way::Layer(done.lines)
            }
            _ => Way::Plain(format!("{} can't do that", layer.label)),
        }
    }

    /// The same if there are new parts.
    fn way_for_parts(
        &mut self,
        layer: &SliderSetting,
        before: &Tree,
        now: &Tree,
        added: Vec<String>,
    ) -> Way {
        if let Some(why) = Self::why_not_on(layer) {
            return Way::Plain(why);
        }
        let view = creatures(now).find(|c| c.name() == Some(&self.name));
        let blocks = view.iter().flat_map(|view| view.primitives());
        let blocks = blocks.filter(|b| b.name().is_some_and(|n| added.iter().any(|a| a == n)));
        let rest = now.apply(blocks.map(|block| Edit::remove(block.node())).collect());
        let rest = rest.map(|rest| self.between(before, &rest, None, 1.0));
        match rest {
            // Hiding only what is new would leave a hole.
            Err(_) | Ok(Err(_)) => {
                Way::Plain("An edit layer can't take parts apart yet".to_owned())
            }
            Ok(Ok(rest)) => {
                if !(rest.lines.is_empty() && rest.left_out.is_empty()) {
                    let what = "This changed more than the new part";
                    self.astray = Some(what.to_owned());
                }
                Way::Parts(added)
            }
        }
    }

    /// The parts that were made on a layer.
    pub fn parts_on_layer(&self, layer: &str) -> Vec<String> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name));
        let blocks = view.iter().flat_map(|view| view.primitives());
        let blocks = blocks.filter(|block| {
            let on = last_line(*block, ON_LAYER).and_then(|line| line.value());
            on.is_some_and(|on| on.text() == layer)
        });
        blocks.filter_map(|b| Some(b.name()?.to_owned())).collect()
    }

    /// The names of the parts in a file, and what it says about each.
    fn blocks_of(&self, tree: &Tree) -> Vec<(String, String)> {
        let view = creatures(tree).find(|c| c.name() == Some(&self.name));
        let blocks = view.iter().flat_map(|view| view.primitives());
        let blocks = blocks.filter_map(|b| Some((b.name()?.to_owned(), b.node().text())));
        blocks.collect()
    }

    /// Puts the parts of one layer on another, or on the plain creature.
    fn with_parts_on(&self, tree: Tree, from: &str, to: Option<&str>) -> Option<Tree> {
        let view = creatures(&tree).find(|c| c.name() == Some(&self.name))?;
        let mut edits = Vec::new();
        for block in view.primitives() {
            let line = last_line(block, ON_LAYER);
            let Some(line) = line.filter(|l| l.value().is_some_and(|on| on.text() == from)) else {
                continue;
            };
            edits.push(match to {
                Some(to) => Edit::replace(line.value()?, to.to_owned())?,
                None => Edit::remove(line.node()),
            });
        }
        tree.apply(edits).ok()
    }

    /// Takes a part off with all that sits on it, in a drag.
    pub(super) fn drop_part(&mut self, part: &str) {
        let points = &self.body().points;
        let start = points.iter().find(|point| point.spline == part);
        let start = start.map(|start| start.joint.clone());
        let is_limb = {
            let creature = self.creature();
            let mut parts = creature.parts.iter();
            parts.any(|own| own.name == part && is_limb(own.kind))
        };
        match start {
            Some(joint) => {
                self.delete(&joint);
            }
            // One that sat on another is gone by now.
            None if is_limb => {}
            None => {
                self.delete_plate(part);
            }
        }
    }

    /// What it takes to get from one file to the other. If a slider has to do it, that comes on
    /// top of what the others in `from` do, and `last` is the file with what it did before.
    fn between(
        &self,
        from: &Tree,
        to: &Tree,
        last: Option<&Tree>,
        at: f64,
    ) -> Result<Difference, Mismatch> {
        let [from, to, last_one] = [from, to, last.unwrap_or(from)].map(|tree| {
            let mut library = Library::default();
            library.files.clone_from(&self.library.files);
            library.files[0].1 = tree.clone();
            library
        });
        let creature = |library| super::sliders::creature_in(library, &self.name);
        let (from, to) = (creature(&from), creature(&to));
        let (Some(from), Some(to)) = (from, to) else {
            return Err(Mismatch::Same);
        };
        let values = from.slider_values(&mut Vec::new());
        let changes = |creature: Option<&crate::Creature<'_>>| {
            let creature = creature.filter(|_| last.is_some());
            creature.map_or(Changes::default(), |creature| {
                let values = creature.slider_values(&mut Vec::new());
                creature.changes(&values, &mut Vec::new())
            })
        };
        let last_one = super::sliders::creature_in(&last_one, &self.name);
        let changes = [changes(Some(&from)), changes(last_one.as_ref())];
        difference_at(
            &from.worked_out(&values),
            &to.worked_out(&values),
            [&changes[0], &changes[1]],
            at,
        )
    }

    fn slider_texts(&self, tree: &Tree) -> Vec<String> {
        let view = creatures(tree).find(|c| c.name() == Some(&self.name));
        let Some(view) = view else {
            return Vec::new();
        };
        let sliders = view.sliders().map(|own| own.node().text().to_owned());
        let params = view.params().map(|own| own.node().text().to_owned());
        sliders.chain(params).collect()
    }
}

/// Whether a line of a slider is about this part.
fn is_about(line: &str, part: &str) -> bool {
    let rest = line.trim_start().strip_prefix(part);
    rest.is_some_and(|rest| rest.starts_with('.'))
}

/// Whether a line of a slider is about the slider, not about what it does.
fn is_setting(line: &str) -> bool {
    let target = line.split('=').next().unwrap_or_default();
    !target.contains('.')
}
