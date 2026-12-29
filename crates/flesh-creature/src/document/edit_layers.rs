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

use std::collections::HashSet;

use flesh_kernel::Vec3;
use flesh_syntax::ast::Expr;
use flesh_syntax::{Edit, Tree, parse};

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
    /// The layer does this from now on. The first of these parts are new and go on it, and all
    /// of them keep what was done to them.
    Both {
        lines: Vec<String>,
        added: Vec<String>,
        direct: Vec<String>,
    },
    /// It has to go on the plain creature, for this reason.
    Plain(String),
    /// Nothing got another shape.
    Elsewhere,
}

/// A layer that is being filled anew, from [`Document::open_layer`].
#[derive(Debug)]
pub struct Refill {
    name: String,
    /// What the file said.
    text: String,
    /// How many steps there were to undo, and what could be repeated.
    undo: usize,
    redo: Vec<String>,
    /// The layers that look different until it is full.
    states: Vec<(String, EditLayer)>,
    value: f64,
    in_hand: Option<String>,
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

    /// Starts filling a layer anew: takes out what it does and takes it in hand, at full
    /// strength. The layers in `aside` are hidden until [`close_layer`](Self::close_layer), so
    /// that what they do is not taken into account and comes on top again afterwards.
    ///
    /// Only lines that `empties` picks are taken out. Parts on the layer stay, because others
    /// may sit on them. Those that are not wanted any more have to be deleted before it is
    /// closed.
    pub fn open_layer(
        &mut self,
        name: &str,
        aside: &[&str],
        empties: impl Fn(&str) -> bool,
    ) -> Option<Refill> {
        self.cancel();
        let layer = self.edit_layer(name)?;
        let state = layer.layer.filter(|state| !state.is_locked)?;
        let all = self.edit_layers().into_iter();
        let others = all.filter(|other| aside.contains(&&*other.name) && other.name != name);
        let others = others.filter_map(|other| Some((other.name, other.layer?)));
        let mut refill = Refill {
            name: name.to_owned(),
            text: self.text(),
            undo: self.undo.len(),
            redo: std::mem::take(&mut self.redo),
            states: others.collect(),
            value: layer.value,
            in_hand: self.in_hand.take(),
        };
        let mut is_open = self.edit_file(|document| {
            let mut lines = document.lines_of(name, |_| true)?;
            lines.retain(|line| is_setting(line) || !empties(line));
            document.with_lines(name, &lines)
        });
        self.release();
        let hidden = |state: EditLayer| EditLayer {
            is_hidden: true,
            ..state
        };
        for (other, state) in &refill.states {
            is_open &= self.set_layer(other, hidden(*state));
            self.release();
        }
        refill.states.push((name.to_owned(), state));
        is_open &= self.set_layer(name, EditLayer::default());
        self.release();
        is_open &= self.set_slider(name, 1.0) && self.pick_layer(Some(name));
        if !is_open {
            self.close_layer(refill, false);
            return None;
        }
        Some(refill)
    }

    /// Ends what [`open_layer`](Self::open_layer) started, as one step to undo. If it is not
    /// done, the creature is as it was before.
    pub fn close_layer(&mut self, refill: Refill, is_done: bool) {
        self.cancel();
        self.in_hand = None;
        if is_done {
            self.set_slider(&refill.name, refill.value);
            for (name, state) in &refill.states {
                self.set_layer(name, *state);
                self.release();
            }
            self.undo.truncate(refill.undo);
            self.undo.push(refill.text);
            self.redo.clear();
        } else {
            self.put_on_table(parse(&refill.text).tree);
            self.undo.truncate(refill.undo);
            self.redo = refill.redo;
        }
        self.in_hand = refill.in_hand;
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
    pub(super) fn lines_of(
        &self,
        slider: &str,
        keeps: impl Fn(&str) -> bool,
    ) -> Option<Vec<String>> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name))?;
        let own = view.sliders().filter(|own| own.name() == Some(slider));
        let lines = own.last()?.lines().filter(|line| match target(*line) {
            Some(Expr::Name(name)) => keeps(name),
            _ => true,
        });
        Some(lines.map(|line| line.node().text().to_owned()).collect())
    }

    pub(super) fn with_slider(&self, name: &str, lines: &[String]) -> Option<Tree> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name))?;
        self.tree()
            .apply(vec![Edit::add_slider(view, name, lines)?])
            .ok()
    }

    pub(super) fn with_lines(&self, name: &str, lines: &[String]) -> Option<Tree> {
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
        let now = self.file();
        let Some(layer) = self.layer_in_hand() else {
            let layer = self.layer_for_touches(before, &now)?;
            if self.slider_texts(before) != self.slider_texts(&now) {
                return None;
            }
            // If that cannot take it, the limb itself does, as if there were no layers.
            let astray = self.astray.take();
            let way = self.way_into(&layer, before, &now);
            self.astray = astray;
            return match way {
                Way::Layer(lines) => self.with_work(before.clone(), &layer.name, lines),
                _ => None,
            };
        };
        if self.slider_texts(before) != self.slider_texts(&now) {
            // That was about the layers and sliders themselves.
            return None;
        }
        match self.way_into(&layer, before, &now) {
            Way::Layer(lines) => self.with_work(before.clone(), &layer.name, lines),
            Way::Parts(parts) => self.with_new_parts(now, &layer.name, &parts),
            Way::Both {
                lines,
                added,
                direct,
            } => {
                let file = self.with_blocks_of(&now, before, |part| !direct.contains(part))?;
                let file = self.with_work(file, &layer.name, lines)?;
                self.with_new_parts(file, &layer.name, &added)
            }
            Way::Plain(why) => {
                self.astray = Some(why);
                None
            }
            Way::Elsewhere => None,
        }
    }

    /// A file in which a layer does this and nothing else.
    fn with_work(&mut self, file: Tree, layer: &str, work: Vec<String>) -> Option<Tree> {
        let table = self.set_tree(file);
        let mut all = self.lines_of(layer, |_| true).unwrap_or_default();
        all.retain(|line| is_setting(line));
        all.extend(work);
        let file = self.with_lines(layer, &all);
        self.set_tree(table);
        file
    }

    /// Puts new parts on a layer.
    fn with_new_parts(&self, file: Tree, layer: &str, parts: &[String]) -> Option<Tree> {
        parts.iter().try_fold(file, |tree, part| {
            let view = creatures(&tree).find(|c| c.name() == Some(&self.name))?;
            let blocks = view.primitives();
            let block = blocks.filter(|block| block.name() == Some(part)).last()?;
            if last_line(block, ON_LAYER).is_some() {
                // The twin of a part on another layer stays with that one.
                return Some(tree);
            }
            let edit = Edit::add_line(block.node(), &format!("{ON_LAYER} = {layer}"))?;
            tree.apply(vec![edit]).ok()
        })
    }

    /// The file with the parts that `which` picks as they are in another one. Those that are
    /// not in there are taken out.
    fn with_blocks_of(
        &self,
        file: &Tree,
        other: &Tree,
        which: impl Fn(&String) -> bool,
    ) -> Option<Tree> {
        let others = self.blocks_of(other);
        let view = creatures(file).find(|c| c.name() == Some(&self.name))?;
        let edits = view.primitives().filter_map(|block| {
            let name = block.name()?.to_owned();
            if !which(&name) {
                return None;
            }
            let text = others.iter().rfind(|(other, _)| *other == name);
            Some(match text {
                Some((_, text)) => Edit::rewrite(block.node(), text),
                None => Edit::remove(block.node()),
            })
        });
        let edits = edits.collect();
        file.apply(edits).ok()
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
        // What the layer made itself is changed for good, and only the rest by what it does.
        let direct: Vec<String> = added.iter().chain(&own).cloned().collect();
        let work = match direct.is_empty() {
            true => self.work_of(layer, before, now, &direct),
            false => {
                let rest = self.with_blocks_of(now, before, |part| direct.contains(part));
                let Some(rest) = rest else {
                    return Way::Plain("An edit layer can't do that".to_owned());
                };
                self.work_of(layer, before, &rest, &direct)
            }
        };
        if direct.is_empty() {
            return work;
        }
        match work {
            Way::Layer(lines) => Way::Both {
                lines,
                added,
                direct,
            },
            _ if added.is_empty() => work,
            Way::Plain(why) => {
                if let Some(why) = Self::why_not_on(layer) {
                    return Way::Plain(why);
                }
                let rest = self.with_blocks_of(now, before, |part| direct.contains(part));
                let rest = rest.map(|rest| self.between(before, &rest, None, 1.0));
                if !matches!(rest, Some(Ok(_))) {
                    // Hiding only what is new would leave a hole.
                    return Way::Plain("An edit layer can't take parts apart yet".to_owned());
                }
                self.astray = Some(why);
                Way::Parts(added)
            }
            _ => match Self::why_not_on(layer) {
                Some(why) => Way::Plain(why),
                None => Way::Parts(added),
            },
        }
    }

    /// The same for all but the parts in `direct`, which are the same in both files.
    fn work_of(
        &mut self,
        layer: &SliderSetting,
        before: &Tree,
        now: &Tree,
        direct: &[String],
    ) -> Way {
        let done = self.between(before, now, None, 1.0);
        let touched: HashSet<_> = match done {
            Ok(done) if done.lines.is_empty() && done.left_out.is_empty() => return Way::Elsewhere,
            Ok(done) if !done.left_out.is_empty() => {
                let what = done.left_out.join(", ");
                return Way::Plain(format!("An edit layer can't change {what}"));
            }
            Ok(done) => done.lines.iter().filter_map(|line| subject(line)).collect(),
            Err(why) => {
                return Way::Plain(match why {
                    Mismatch::Gone(_) => "An edit layer can't take parts off yet".to_owned(),
                    _ => "An edit layer can't add joints to other parts or take them out yet"
                        .to_owned(),
                });
            }
        };
        if let Some(why) = Self::why_not_on(layer) {
            return Way::Plain(why);
        }
        // From the creature without this layer to how it looks now, all of it is the layer's.
        let table = (self.tree().clone(), self.settled.clone());
        self.set_tree(before.clone());
        let from = self.without_slider(&layer.name);
        let had = self.lines_of(&layer.name, |_| true).unwrap_or_default();
        self.set_tree(table.0.clone());
        let to = self.without_slider(&layer.name).map(|tree| {
            self.set_tree(tree);
            self.settled = Settled::new();
            self.file()
        });
        self.set_tree(table.0);
        self.settled = table.1;
        let whole = from.zip(to).and_then(|(from, to)| {
            let to = match direct.is_empty() {
                true => to,
                false => self.with_blocks_of(&to, &from, |part| direct.contains(part))?,
            };
            Some((from, to))
        });
        let whole = whole.map(|(from, to)| self.between(&from, &to, Some(before), layer.value));
        match whole {
            Some(Ok(done)) if done.left_out.is_empty() && !done.is_extreme => {
                // What nobody has touched keeps its line, with the very same numbers.
                let is_touched =
                    |line: &String| subject(line).is_some_and(|s| touched.contains(&s));
                let kept = had
                    .into_iter()
                    .filter(|line| !is_setting(line) && !is_touched(line));
                Way::Layer(
                    kept.chain(done.lines.into_iter().filter(is_touched))
                        .collect(),
                )
            }
            _ => Way::Plain(format!("{} can't do that", layer.label)),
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
    pub(super) fn blocks_of(&self, tree: &Tree) -> Vec<(String, String)> {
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
pub(super) fn is_about(line: &str, part: &str) -> bool {
    let rest = line.trim_start().strip_prefix(part);
    rest.is_some_and(|rest| rest.starts_with('.'))
}

/// The part that a line of a slider is about, and what about it. Where the points of a limb are
/// takes several lines, which only make sense together.
fn subject(line: &str) -> Option<(String, String)> {
    let target = line.split(['=', '*', '+', '-']).next()?.trim();
    let (part, property) = target.split_once('.')?;
    let property = match property {
        "stretch" | "turn" | "start" => "points",
        property => property,
    };
    Some((part.to_owned(), property.to_owned()))
}

/// Whether a line of a slider is about the slider, not about what it does.
fn is_setting(line: &str) -> bool {
    let target = line.split('=').next().unwrap_or_default();
    !target.contains('.')
}
