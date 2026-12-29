//! Sliders that the artist makes by reshaping the creature.
//!
//! In the file, every part is as it is with all sliders at 0. On the table it is as the
//! artist sees it: [`settle`] puts what the sliders do into the numbers, so that every tool
//! can go on as if there were no sliders, and [`unsettle`] takes it out again for the file.

use std::collections::HashMap;

use flesh_kernel::{Armature, Scar};
use flesh_syntax::ast::Expr;
use flesh_syntax::{Edit, Tree, Unit, parse};

use super::{Document, own_block, word};
use crate::body::{is_fat, properties};
use crate::library::creatures;
use crate::reshape::{
    Changes, Difference, Mismatch, count_points, difference, fine, rewritten, short, written,
};
use crate::value::Value;
use crate::{Creature, Library};

/// What [`settle`] wrote for a property of a part, and what the file has there instead, if
/// it has anything.
pub(super) type Settled = HashMap<(String, String), (String, Option<String>)>;

/// The creature is being reshaped to make a slider out of that.
pub(super) struct Shaping {
    /// The slider that gets a new shape, if it is not a new one.
    slider: Option<String>,
    /// The file as it was, to go back to.
    before: String,
    /// The creature that the slider starts from.
    from: String,
    /// How many edits could be undone.
    edits: usize,
}

/// A slider that has just been made.
#[derive(Debug, Clone, PartialEq)]
pub struct Shaped {
    pub name: String,
    /// What changed that a slider cannot change, such as "eye1's iris".
    pub left_out: Vec<String>,
}

/// Finds a creature in the first file, with its own body marked.
pub(super) fn on_table<'a>(library: &'a Library, name: &str) -> Creature<'a> {
    // Edits change values and never what a creature inherits.
    let mut creature = library
        .creature(name)
        .expect("the creature was there when it was opened");
    let (_, tree) = &library.files[0];
    let own = creatures(tree).find(|c| c.name() == Some(name));
    creature.settled = own.map(|own| own.node());
    creature
}

/// How many steps there are to a unit in the numbers that sliders come up with.
const GRID: f64 = 1e6;

/// A number with what the sliders do in it.
///
/// It is always one of a fixed grid, a thousandth of a millimeter apart. What the file holds is
/// rounded much finer than that, see [`fine`]. So a number that nobody touches is on the same
/// spot of the grid after it has gone into the file and back, however often that happens.
/// Without the grid, what is rounded off adds up from edit to edit, and limbs wander away.
fn on_grid(x: f64) -> String {
    format!("{:?}", (x * GRID).round() / GRID)
}

/// Puts what the sliders do into the numbers of the creature's own parts.
fn settle(library: &Library, name: &str) -> Option<(Tree, Settled)> {
    let creature = on_table(library, name);
    let sliders = creature.slider_values(&mut Vec::new());
    let changes = creature.changes(&sliders, &mut Vec::new());
    if changes.is_empty() {
        return None;
    }
    let (_, tree) = &library.files[0];
    let view = creatures(tree).find(|c| c.name() == Some(name))?;
    let mut settled = Settled::new();
    let mut edits = Vec::new();
    for (key, change) in &changes {
        let (part_name, property) = key;
        let Some(part) = creature.parts.iter().find(|part| part.name == part_name) else {
            if is_fat("layer", part_name)
                && let Some(Value::Number(amount)) = change.apply("layer", property, None, 0)
            {
                let amount = on_grid(amount);
                edits.push(Edit::add_primitive(
                    view,
                    "layer",
                    part_name,
                    &[(property, &amount)],
                )?);
                settled.insert(key.clone(), (amount, None));
            }
            continue;
        };
        let values = properties(part, &sliders, &mut Vec::new());
        let count = count_points(&values);
        let old = values.get(&**property);
        let Some(new) = change.apply(part.kind, property, old, count) else {
            continue;
        };
        if let Some(source) = creature.own_value(part, property) {
            let text = rewritten(source, &sliders, property, &new, &on_grid);
            edits.push(Edit::replace(source.node, &*text)?);
            settled.insert(key.clone(), (text, Some(source.node.text())));
        } else if !part.properties.iter().any(|p| p.name == property)
            && let Some(block) = own_block(tree, name, part.kind, part.name)
        {
            let text = written(property, &new, &on_grid);
            edits.push(Edit::set_property(block.node(), property, &text)?);
            settled.insert(key.clone(), (text, None));
        }
    }
    Some((tree.apply(edits).ok()?, settled))
}

/// The file as it is with all sliders at 0. `settled` tells what has not been touched since,
/// which gets the text back that it had.
pub(super) fn unsettle(library: &Library, name: &str, settled: &Settled) -> Option<Tree> {
    let creature = on_table(library, name);
    let sliders = creature.slider_values(&mut Vec::new());
    let changes: Changes = creature.changes(&sliders, &mut Vec::new());
    if changes.is_empty() {
        return None;
    }
    let (_, tree) = &library.files[0];
    let mut edits = Vec::new();
    for (key, change) in &changes {
        let (part_name, property) = key;
        let Some(part) = creature.parts.iter().find(|part| part.name == part_name) else {
            continue;
        };
        let Some(source) = creature.own_value(part, property) else {
            continue;
        };
        let line = source.node.parent()?;
        let before = settled.get(key);
        if let Some((text, before)) = before
            && *text == source.node.text()
        {
            edits.push(match before {
                Some(before) => Edit::replace(source.node, &**before)?,
                None if is_fat(part.kind, part.name) => Edit::remove(line.parent()?),
                None => Edit::remove(line),
            });
            continue;
        }
        let values = properties(part, &sliders, &mut Vec::new());
        let count = count_points(&values);
        let Some(old) = change.undo(part.kind, property, values.get(&**property), count) else {
            continue;
        };
        // What has not moved keeps the number or the formula that it had.
        let before = before.and_then(|(_, before)| before.as_ref());
        let before =
            before.map(|before| parse(&format!("trait t {{ params {{ x = {before}\n}} }}")).tree);
        let text = before.as_ref().and_then(|before| {
            let line = creatures(before).next()?.params().next()?;
            let node = line.default()?;
            Some(rewritten(
                source.with(node),
                &sliders,
                property,
                &old,
                &fine,
            ))
        });
        let text = text.unwrap_or_else(|| written(property, &old, &fine));
        edits.push(Edit::replace(source.node, text)?);
    }
    tree.apply(edits).ok()
}

/// The file with one slider somewhere else.
fn with_value(library: &Library, name: &str, slider: &str, value: f64) -> Option<Tree> {
    let creature = library.creature(name).ok()?;
    let (_, tree) = &library.files[0];
    let view = creatures(tree).find(|c| c.name() == Some(name))?;
    let value = short((value * 1e4).round() / 1e4);
    // What stays where it is keeps the way it is written.
    let is_there = |old: Option<flesh_syntax::Node<'_>>| {
        old.is_some_and(|old| old.text().parse::<f64>().ok() == value.parse().ok())
    };
    let edit = if creature.reshapers.iter().any(|r| r.name == slider) {
        match view.sliders().filter(|s| s.name() == Some(slider)).last() {
            Some(own) => {
                let mut lines = own.lines();
                let line = lines.find(|line| matches!(target(*line), Some(Expr::Name("value"))));
                if is_there(line.and_then(|line| line.value())) {
                    return Some(tree.clone());
                }
                Edit::set_property(own.node(), "value", value)?
            }
            None => Edit::add_slider(view, slider, &[format!("value = {value}")])?,
        }
    } else if creature.sliders().iter().any(|s| s.name() == slider) {
        match view.params().filter(|p| p.name() == Some(slider)).last() {
            Some(own) if is_there(own.default()) => return Some(tree.clone()),
            Some(own) => Edit::replace(own.default()?, value)?,
            None => Edit::add_param(view, &format!("{slider} = {value}"))?,
        }
    } else {
        return None;
    };
    tree.apply(vec![edit]).ok()
}

impl Document {
    /// Takes a file as it is with all sliders at 0, and puts what they do into it.
    pub(super) fn put_on_table(&mut self, file: Tree) {
        self.set_tree(file);
        self.settled = Settled::new();
        if let Some((tree, settled)) = settle(&self.library, &self.name) {
            self.set_tree(tree);
            self.settled = settled;
        }
    }

    /// The file as it will be saved.
    pub(super) fn file(&self) -> Tree {
        unsettle(&self.library, &self.name, &self.settled).unwrap_or_else(|| self.tree().clone())
    }

    /// The creature with all sliders that reshape it at 0, which all of its variants come
    /// from. `None` if it has no sliders at all.
    pub fn original(&self) -> Option<Armature> {
        if self.slider_settings().is_empty() {
            return None;
        }
        let mut library = self.library.clone();
        library.files[0].1 = self.file();
        let mut creature = library.creature(&self.name).ok()?;
        for slider in &mut creature.reshapers {
            slider.set = Some(0.0);
        }
        let shown = creature.build_shown();
        shown.or_else(|| creature.build().armature)
    }

    /// The same for an earlier version of what is on the table.
    pub(super) fn file_of(&mut self, tree: &Tree, settled: &Settled) -> Tree {
        let now = self.set_tree(tree.clone());
        let file = unsettle(&self.library, &self.name, settled);
        self.set_tree(now);
        file.unwrap_or_else(|| tree.clone())
    }

    /// Moves a slider. Returns whether it exists.
    pub fn set_slider(&mut self, name: &str, value: f64) -> bool {
        self.cancel();
        let file = self.file();
        self.move_sliders(&file, &[(name.to_owned(), value)])
    }

    /// Moves sliders, as an edit that can be undone. Call this for every move of the pointer,
    /// as with [`drag`](Self::drag), always with the same sliders. Returns whether they
    /// exist.
    pub fn tune_sliders(&mut self, sliders: &[(String, f64)]) -> bool {
        let names: Vec<_> = sliders.iter().map(|(name, _)| &**name).collect();
        let mut drag = self.start(&format!("slider {}", names.join(" ")));
        let file = match drag.file.take() {
            Some(file) => file,
            None => self.file_of(&drag.before, &drag.settled),
        };
        let exists = self.move_sliders(&file, sliders);
        if !exists {
            self.set_tree(drag.before.clone());
            self.settled.clone_from(&drag.settled);
        }
        drag.file = Some(file);
        self.drag = Some(drag);
        exists
    }

    fn move_sliders(&mut self, file: &Tree, sliders: &[(String, f64)]) -> bool {
        let now = self.set_tree(file.clone());
        for (slider, value) in sliders {
            let Some(tree) = with_value(&self.library, &self.name, slider, *value) else {
                self.set_tree(now);
                return false;
            };
            self.set_tree(tree);
        }
        let tree = self.tree().clone();
        self.put_on_table(tree);
        true
    }

    /// Whether a slider was made by reshaping the creature in this file, so that it can be
    /// given another shape, another name, or be taken out.
    pub fn is_own_slider(&self, name: &str) -> bool {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name));
        let own = |slider: flesh_syntax::ast::Slider<'_>| {
            let mut lines = slider.lines();
            slider.name() == Some(name)
                && lines.any(|line| !matches!(target(line), Some(Expr::Name("value"))))
        };
        view.is_some_and(|view| view.sliders().any(own))
    }

    /// Whether everything that is changed goes into a slider now.
    pub fn is_shaping(&self) -> bool {
        self.shaping.is_some()
    }

    /// The slider that is being changed, if it is not a new one.
    pub fn shaped_slider(&self) -> Option<crate::SliderSetting> {
        let name = self.shaping.as_ref()?.slider.as_ref()?;
        let mut all = self.sliders_before()?.into_iter();
        all.find(|slider| slider.name == *name)
    }

    fn sliders_before(&self) -> Option<Vec<crate::SliderSetting>> {
        let mut library = Library::default();
        let (file, _) = &self.library.files[0];
        library.add(&**file, &self.shaping.as_ref()?.before).ok()?;
        library
            .files
            .extend(self.library.files[1..].iter().cloned());
        Some(library.creature(&self.name).ok()?.slider_settings())
    }

    /// From now on, all that is changed goes into a slider, until
    /// [`finish_shaping`](Self::finish_shaping) or [`cancel_shaping`](Self::cancel_shaping).
    /// With the name of a slider, the creature takes the shape that it has all the way up,
    /// to change that. Returns false if there is no such slider in this file.
    pub fn start_shaping(&mut self, slider: Option<&str>) -> bool {
        self.cancel();
        if self.shaping.is_some() {
            return false;
        }
        let before = self.text();
        let mut from = before.clone();
        if let Some(name) = slider {
            let Some(without) = self.wearing(name) else {
                self.put_on_table(parse(&before).tree);
                return false;
            };
            from = without;
        }
        self.redo.clear();
        self.shaping = Some(Shaping {
            slider: slider.map(str::to_owned),
            before,
            from,
            edits: self.undo.len(),
        });
        true
    }

    /// Puts what a slider does at 1 into the creature, takes the slider out, and returns the
    /// file without either.
    fn wearing(&mut self, slider: &str) -> Option<String> {
        if !self.is_own_slider(slider) {
            return None;
        }
        let file = self.file();
        self.set_tree(file.clone());
        let without = self.without_slider(slider)?;
        self.move_sliders(&file, &[(slider.to_owned(), 1.0)])
            .then_some(())?;
        let worn = self.without_slider(slider)?;
        self.set_tree(worn);
        // Nothing gets its old text back, because that is from before.
        self.settled = Settled::new();
        let worn = self.file();
        self.put_on_table(worn);
        Some(without.text())
    }

    pub(super) fn without_slider(&self, slider: &str) -> Option<Tree> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name))?;
        let own = view.sliders().filter(|own| own.name() == Some(slider));
        let edits = own.map(|own| Edit::remove(own.node())).collect();
        self.tree().apply(edits).ok()
    }

    /// Makes a slider of all that has changed since [`start_shaping`](Self::start_shaping),
    /// and leaves it all the way up. That is one step to undo. The group is the title that
    /// it goes under, or nothing.
    ///
    /// `is_sculpted` tells that strokes will go with it, and then the shape of the parts can be
    /// as it was. See [`Scar::on_slider`].
    pub fn finish_shaping(
        &mut self,
        label: &str,
        group: &str,
        is_sculpted: bool,
    ) -> Result<Shaped, Mismatch> {
        self.cancel();
        let Some(shaping) = self.shaping.take() else {
            return Err(Mismatch::Same);
        };
        let table = (self.tree().clone(), self.settled.clone());
        let shaped = self.try_shaping(&shaping, [label, group], is_sculpted);
        match shaped {
            Ok((file, shaped)) => {
                self.undo.truncate(shaping.edits);
                self.undo.push(shaping.before);
                self.redo.clear();
                self.put_on_table(file);
                Ok(shaped)
            }
            Err(why) => {
                (_, self.settled) = (self.set_tree(table.0), table.1);
                self.shaping = Some(shaping);
                Err(why)
            }
        }
    }

    fn try_shaping(
        &mut self,
        shaping: &Shaping,
        [label, group]: [&str; 2],
        is_sculpted: bool,
    ) -> Result<(Tree, Shaped), Mismatch> {
        let mut library = Library::default();
        library.files.clone_from(&self.library.files);
        library.files[0].1 = parse(&shaping.from).tree;
        let from = library.creature(&self.name).map_err(|_| Mismatch::Same)?;
        let file = self.file();
        self.set_tree(file);
        let to = self.creature();
        let values = from.slider_values(&mut Vec::new());
        let others = from.changes(&values, &mut Vec::new());
        let shapes = [from.worked_out(&values), to.worked_out(&values)];
        let done = match difference(&shapes[0], &shapes[1], &others) {
            Err(Mismatch::Same) if is_sculpted => Difference::default(),
            done => done?,
        };

        self.set_tree(parse(&shaping.before).tree);
        let label = quotable(label);
        let label = if label.is_empty() { "Slider" } else { &label };
        let mut named = vec![format!("label = \"{label}\"")];
        let group = quotable(group);
        if !group.is_empty() {
            named.push(format!("group = \"{group}\""));
        }
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name));
        let view = view.ok_or(Mismatch::Same)?;
        let (name, edit) = match &shaping.slider {
            Some(name) => {
                let own = view.sliders().filter(|own| own.name() == Some(name)).last();
                let own = own.ok_or(Mismatch::Same)?;
                let mut lines = named;
                for line in own.lines() {
                    match target(line) {
                        Some(Expr::Name("value")) => lines.push("value = 1".to_owned()),
                        Some(Expr::Name("label" | "group")) => {}
                        Some(Expr::Name(_)) => lines.push(line.node().text()),
                        _ => {}
                    }
                }
                lines.extend(done.lines);
                (name.clone(), Edit::rewrite_slider(own, &lines))
            }
            None => {
                let name = self.free_slider_name(label);
                let mut lines = named;
                lines.extend(["value = 1", "range = [-1, 1]"].map(str::to_owned));
                lines.extend(done.lines);
                let edit = Edit::add_slider(view, &name, &lines);
                (name, edit)
            }
        };
        let edits = edit.into_iter().collect();
        let tree = self.tree().apply(edits).map_err(|_| Mismatch::Same)?;
        let left_out = done.left_out;
        Ok((tree, Shaped { name, left_out }))
    }

    pub(super) fn free_slider_name(&self, label: &str) -> String {
        let stem = word(&label.to_lowercase());
        let creature = self.creature();
        let is_taken = |name: &str| {
            creature.reshapers.iter().any(|slider| slider.name == name)
                || creature
                    .sliders()
                    .iter()
                    .any(|slider| slider.name() == name)
        };
        let names = (2..).map(|i| format!("{stem}_{i}"));
        let mut names = std::iter::once(stem.clone()).chain(names);
        names.find(|name| !is_taken(name)).unwrap_or(stem)
    }

    /// Puts the creature back to how it was before [`start_shaping`](Self::start_shaping).
    pub fn cancel_shaping(&mut self) {
        self.cancel();
        if let Some(shaping) = self.shaping.take() {
            self.undo.truncate(shaping.edits);
            self.redo.clear();
            self.put_on_table(parse(&shaping.before).tree);
        }
    }

    /// Takes a slider out, with all that it does. Finish with [`release`](Self::release).
    /// Returns false if it is not in this file.
    pub fn delete_slider(&mut self, name: &str) -> bool {
        if !self.is_own_slider(name) {
            return false;
        }
        let parts = self.parts_on_layer(name);
        let is_done = self.edit_file(|document| document.without_slider(name));
        if is_done {
            for part in parts {
                self.also(|document| document.drop_part(&part));
            }
        }
        is_done
    }

    /// Calls a slider something else, or puts it under a title. `None` leaves that as it is.
    /// Finish with [`release`](Self::release). Returns false if it is not in this file.
    pub fn label_slider(&mut self, name: &str, label: Option<&str>, group: Option<&str>) -> bool {
        if !self.is_own_slider(name) {
            return false;
        }
        self.edit_file(|document| {
            let mut tree = document.tree().clone();
            for (property, text) in [("label", label), ("group", group)] {
                let Some(text) = text else {
                    continue;
                };
                let view = creatures(&tree).find(|c| c.name() == Some(&document.name))?;
                let own = view
                    .sliders()
                    .filter(|own| own.name() == Some(name))
                    .last()?;
                let text = quotable(text);
                let line = own.lines().find(
                    |line| matches!(target(*line), Some(Expr::Name(name)) if name == property),
                );
                let edit = match line {
                    Some(line) if text.is_empty() => Edit::remove(line.node()),
                    None if text.is_empty() => continue,
                    _ => Edit::set_property(own.node(), property, format!("\"{text}\""))?,
                };
                tree = tree.apply(vec![edit]).ok()?;
            }
            Some(tree)
        })
    }

    /// How many times larger the real creature is than its numbers.
    pub fn scale(&self) -> f64 {
        self.creature().scale()
    }

    /// Returns whether it could be changed.
    pub fn set_scale(&mut self, scale: f64) -> bool {
        if !(scale.is_finite() && scale > 0.0) {
            return false;
        }
        // Exact enough that a size that was typed comes back the same.
        let digits = (6 - scale.log10().floor() as i32).clamp(0, 12) as usize;
        let text = format!("{scale:.digits$}");
        let text = match text.contains('.') {
            true => text.trim_end_matches('0').trim_end_matches('.'),
            false => &text,
        };
        self.set_size("scale", Some(text.to_owned()))
    }

    /// What the artist picked to see its size in.
    pub fn unit(&self) -> Option<Unit> {
        self.creature().unit()
    }

    /// `None` picks the one that fits best. Returns whether it could be changed.
    pub fn set_unit(&mut self, unit: Option<Unit>) -> bool {
        self.set_size("unit", unit.map(|unit| format!("\"{}\"", unit.name())))
    }

    fn set_size(&mut self, property: &str, value: Option<String>) -> bool {
        self.edit_file(|document| {
            let tree = document.tree();
            let view = creatures(tree).find(|c| c.name() == Some(&document.name))?;
            let mut lines = view.size();
            let line = lines
                .find(|line| matches!(target(*line), Some(Expr::Name(name)) if name == property));
            let edit = match (line, value) {
                (Some(line), Some(value)) => {
                    Edit::set_property(line.node().parent()?, property, value)?
                }
                (Some(line), None) => Edit::remove(line.node()),
                (None, Some(value)) => Edit::add_size(view, &format!("{property} = {value}"))?,
                (None, None) => return Some(tree.clone()),
            };
            tree.apply(vec![edit]).ok()
        })
    }

    /// Changes the file, instead of what is on the table.
    pub(super) fn edit_file(&mut self, edit: impl FnOnce(&Self) -> Option<Tree>) -> bool {
        self.cancel();
        let drag = self.start("");
        let file = self.file();
        self.set_tree(file);
        let edited = edit(self);
        let is_done = edited.is_some();
        match edited {
            Some(tree) => self.put_on_table(tree),
            None => {
                self.set_tree(drag.before.clone());
            }
        }
        self.drag = Some(drag);
        is_done
    }

    /// Lets each stroke that belongs to a slider show as much as that slider says. Those of a
    /// slider that is not there, such as the one that is being changed, show in full. Only
    /// strokes that `which` picks change.
    pub fn dose_strokes(&mut self, strokes: &mut [Vec<Scar>], which: impl Fn(&Scar) -> bool) {
        self.sculpted.clear();
        let mut scars = strokes.iter_mut().flatten();
        let mut scars = scars
            .by_ref()
            .filter(|scar| scar.slider().is_some())
            .peekable();
        if scars.peek().is_none() {
            return;
        }
        let settings = self.slider_settings();
        for scar in scars {
            let Some(name) = scar.slider().cloned() else {
                continue;
            };
            let setting = settings.iter().find(|slider| *slider.name == *name);
            if which(scar) {
                scar.set_dose(setting.map_or(1.0, |slider| slider.shows() as f32));
            }
            if !self.sculpted.contains(&*name) {
                self.sculpted.insert(name.to_string());
            }
        }
    }

    /// Takes out what sliders do to parts that are gone, so that it does not turn up on a new
    /// one with the same name.
    pub(super) fn tidy_sliders(&mut self) {
        let creature = self.creature();
        let is_there = |part: &str| {
            is_fat("layer", part) || creature.parts.iter().any(|known| known.name == part)
        };
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name));
        let mut edits = Vec::new();
        for slider in view.iter().flat_map(|view| view.sliders()) {
            let does = slider.lines().filter_map(|line| match target(line) {
                Some(Expr::Field { base, .. }) => Some((line, is_there(&base.text()))),
                _ => None,
            });
            let does: Vec<_> = does.collect();
            let is_sculpted = slider
                .name()
                .is_some_and(|name| self.sculpted.contains(name));
            // An empty layer is still one to work on, and it may have parts.
            let is_layer = slider
                .lines()
                .any(|line| matches!(target(line), Some(Expr::Name("layer"))));
            let is_kept = is_sculpted || is_layer;
            if !does.is_empty() && !is_kept && does.iter().all(|(_, is_there)| !is_there) {
                edits.push(Edit::remove(slider.node()));
            } else {
                let gone = does.iter().filter(|(_, is_there)| !is_there);
                edits.extend(gone.map(|(line, _)| Edit::remove(line.node())));
            }
        }
        if !edits.is_empty()
            && let Ok(tree) = self.tree().apply(edits)
        {
            self.set_tree(tree);
        }
    }
}

/// The creature of this name, if the files make sense.
pub(super) fn creature_in<'a>(library: &'a Library, name: &str) -> Option<Creature<'a>> {
    library.creature(name).ok()
}

/// Text that can stand between quotes in a file.
pub(super) fn quotable(text: &str) -> String {
    let text = text.replace(|c: char| c == '"' || c.is_control(), " ");
    text.trim().chars().take(40).collect()
}

pub(super) fn target(line: flesh_syntax::ast::Assignment<'_>) -> Option<Expr<'_>> {
    line.target()?.expr()
}

/// The items of a list that a slider has for the points of a limb, with one more or less.
pub(super) fn renumbered(
    line: flesh_syntax::ast::Assignment<'_>,
    limb: &str,
    count: usize,
    (gone, new): (Option<usize>, Option<usize>),
) -> Option<Edit> {
    let Some(Expr::Field { base, name }) = target(line) else {
        return None;
    };
    let is_per_point =
        matches!(name, "stretch" | "turn") || super::points::PER_POINT.contains(&name);
    let list = line.value()?;
    let Some(Expr::List(items)) = list.expr() else {
        return None;
    };
    if base.text() != limb || !is_per_point || items.len() != count {
        return None;
    }
    let mut items: Vec<_> = items.iter().map(|item| item.text()).collect();
    if let Some(gone) = gone {
        items.remove(gone);
    }
    if let Some(new) = new {
        // The bone is in two now, and both are as the one was.
        items.insert(new, items[new].clone());
    }
    Edit::replace(list, format!("[{}]", items.join(", ")))
}

/// What a line of a slider does on the other side of the body.
pub(super) fn mirrored_value(
    property: &str,
    line: flesh_syntax::ast::Assignment<'_>,
) -> Option<String> {
    let value = line.value()?;
    if property == "skin" {
        return super::across::mirrored_skin(value);
    }
    let flips: [bool; 3] = match property {
        "turn" => [false, true, true],
        "start" | "outline" | "front" | "lift" | "toward" | "hook" | "up" | "from_offset"
        | "to_offset" | "from_offsets" | "to_offsets" | "edge" => [true, false, false],
        _ => return Some(value.text()),
    };
    let flipped = |tuple: flesh_syntax::Node<'_>| {
        let Some(Expr::Tuple(numbers)) = tuple.expr() else {
            return None;
        };
        let numbers = numbers.iter().zip(flips).map(|(number, flips)| {
            let text = number.text();
            match text.strip_prefix('-') {
                _ if !flips || text == "0" => text,
                Some(rest) if !rest.contains([' ', '(']) => rest.to_owned(),
                _ if text.contains(' ') => format!("-({text})"),
                _ => format!("-{text}"),
            }
        });
        let numbers: Vec<_> = numbers.collect();
        Some(format!("({})", numbers.join(", ")))
    };
    match value.expr()? {
        Expr::List(items) => {
            let items = items.into_iter().map(flipped).collect::<Option<Vec<_>>>()?;
            Some(format!("[{}]", items.join(", ")))
        }
        _ => flipped(value),
    }
}
