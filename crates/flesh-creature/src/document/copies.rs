//! Copied limbs on an edit layer of their own, with what the artist does to each of them on a
//! layer above that.
//!
//! So a limb can be made like the first one again and gets all that is new there, while its
//! own touches come on top of that again. The artist does not have to think of the layers:
//! [`Document::release`] puts what was done to a copied limb on the upper one by itself.

use std::collections::{HashMap, HashSet};

use flesh_syntax::Tree;
use flesh_syntax::ast::Expr;

use super::edit_layers::is_about;
use super::{Document, Work, sliders::target};
use crate::graft::all_on;
use crate::library::creatures;
use crate::{EditLayer, SliderSetting};

/// What is copied goes here.
pub const COPIED: &str = "copied_limbs";
/// What is done to the copies goes here.
pub const TOUCHES: &str = "own_touches";
/// The line of the lower one that names the limbs.
const ONTO: &str = "onto";

/// What [`Document::duplicate_under`] did.
#[derive(Debug)]
pub struct Copied {
    /// What each limb got.
    pub works: Vec<Work>,
    /// The parts whose copied work was made anew, and with it their copied strokes.
    pub parts: HashSet<String>,
    /// Whether the file is another one now, which is one step to undo then.
    pub is_changed: bool,
}

impl Document {
    /// The limbs that were made like another one on the layer for that.
    pub fn copied_limbs(&self) -> Vec<String> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name));
        let own = view.iter().flat_map(|view| view.sliders());
        let Some(own) = own.filter(|own| own.name() == Some(COPIED)).last() else {
            return Vec::new();
        };
        let mut lines = own.lines();
        let line = lines.find(|line| matches!(target(*line), Some(Expr::Name(ONTO))));
        let text = line.and_then(|line| Some(line.value()?.text()));
        let text = text.unwrap_or_default();
        let names = text.trim_matches(['[', ']']).split(',').map(str::trim);
        names
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Limbs with all that is on them.
    fn trees_of<'a>(&self, limbs: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
        let creature = self.creature();
        let is_there = |name: &str| creature.parts.iter().any(|part| part.name == name);
        let limbs = limbs.into_iter().filter(|limb| is_there(limb)).collect();
        let all = all_on(&creature, limbs).into_iter();
        all.map(str::to_owned).collect()
    }

    /// Makes other limbs like `from`, as [`duplicate`](Self::duplicate) does, but on a layer
    /// under their own touches. If `starts_over`, those touches go.
    ///
    /// Returns `None` and leaves the creature as it was if this cannot be done.
    pub fn duplicate_under(
        &mut self,
        from: &str,
        onto: &[&str],
        mirrors: bool,
        starts_over: bool,
    ) -> Option<Copied> {
        self.cancel();
        if self.shaping.is_some() || self.is_in_the_way() {
            return None;
        }
        let text = self.text();
        let steps = self.undo.len();
        let redo = std::mem::take(&mut self.redo);
        let in_hand = self.in_hand.take();
        let done = self.try_duplicating_under(from, onto, mirrors, starts_over);
        self.in_hand = in_hand;
        self.undo.truncate(steps);
        let Some((works, parts)) = done else {
            self.cancel();
            self.put_on_table(flesh_syntax::parse(&text).tree);
            self.redo = redo;
            return None;
        };
        let is_changed = self.text() != text;
        if is_changed {
            self.undo.push(text);
        } else {
            self.redo = redo;
        }
        Some(Copied {
            works,
            parts,
            is_changed,
        })
    }

    /// Whether something else has the name of one of the layers, or the lower one is locked.
    fn is_in_the_way(&self) -> bool {
        let settings = self.slider_settings();
        let mut taken = settings
            .iter()
            .filter(|s| [COPIED, TOUCHES].contains(&&*s.name));
        taken.any(|slider| {
            slider.layer.is_none_or(|layer| layer.is_locked) || !self.is_own_slider(&slider.name)
        })
    }

    fn try_duplicating_under(
        &mut self,
        from: &str,
        onto: &[&str],
        mirrors: bool,
        starts_over: bool,
    ) -> Option<(Vec<Work>, HashSet<String>)> {
        // The first limb as it is to be seen now, with all of its own touches.
        let works = self.duplicate(from, onto, mirrors)?;
        self.cancel();
        let limbs: Vec<&str> = works.iter().map(|work| &*work.limbs[0][1]).collect();
        let mut parts = self.trees_of(limbs.iter().copied());

        for (name, label) in [(COPIED, "Copied limbs"), (TOUCHES, "Own touches")] {
            if self.edit_layers().iter().any(|layer| layer.name == name) {
                continue;
            }
            let label = format!("label = \"{label}\"");
            let lines = [&*label, "layer = true", "value = 1", "range = [0, 1]"];
            let lines = lines.map(str::to_owned);
            self.edit_file(|document| document.with_slider(name, &lines))
                .then_some(())?;
            self.release();
        }
        let mut all = self.copied_limbs();
        let known = self.trees_of(all.iter().map(|limb| &**limb));
        all.retain(|limb| known.contains(limb) && !limbs.contains(&&**limb));
        all.extend(limbs.iter().map(|limb| (*limb).to_owned()));
        let is_known = |line: &String| target_name(line) == Some(ONTO);
        self.edit_file(|document| {
            let mut lines = document.lines_of(COPIED, |_| true)?;
            lines.retain(|line| !is_known(line));
            // After the settings that every layer has.
            let at = lines.iter().take_while(|line| !line.contains('.'));
            let at = at.count().min(lines.len());
            lines.insert(at, format!("{ONTO} = [{}]", all.join(", ")));
            document.with_lines(COPIED, &lines)
        })
        .then_some(())?;
        self.release();
        self.set_layer(COPIED, EditLayer::default()).then_some(())?;
        self.release();

        // What came along the last time and is not on the first one any more goes.
        let there = |work: &Work| {
            let copies = work.copies.iter().map(|(both, _)| both);
            let all = work.limbs.iter().chain(copies);
            all.map(|[_, there]| there.clone()).collect::<Vec<_>>()
        };
        let there: HashSet<String> = works.iter().flat_map(there).collect();
        for part in self.parts_on_layer(COPIED) {
            if parts.contains(&part) && !there.contains(&part) {
                self.drop_part(&part);
                self.release();
            }
        }

        let is_anew = |line: &str| parts.iter().any(|part| is_about(line, part));
        if starts_over {
            self.edit_file(|document| {
                let mut lines = document.lines_of(TOUCHES, |_| true)?;
                lines.retain(|line| !is_anew(line));
                document.with_lines(TOUCHES, &lines)
            })
            .then_some(())?;
            self.release();
        }
        // All that comes on top of the copies.
        let above = self.edit_layers().into_iter().map(|layer| layer.name);
        let above: Vec<_> = above.skip_while(|name| name != COPIED).skip(1).collect();
        let above: Vec<_> = above.iter().map(|name| &**name).collect();
        let refill = self.open_layer(COPIED, &above, is_anew)?;
        self.drag = Some(self.start(""));
        let is_done = works.iter().all(|work| self.take_work(work).is_some());
        if is_done {
            self.release();
        }
        self.close_layer(refill, is_done);
        // What had to go on the plain creature did, and that is nothing to tell of.
        self.astray = None;
        parts.extend(there);
        is_done.then_some((works, parts))
    }

    /// The layer for what has changed since `before`, if that was all done to copied limbs.
    pub(super) fn layer_for_touches(&self, before: &Tree, now: &Tree) -> Option<SliderSetting> {
        let copied = self.copied_limbs();
        if copied.is_empty() {
            return None;
        }
        let mut layers = self.edit_layers().into_iter();
        let layer = layers.find(|layer| layer.name == TOUCHES)?;
        if Self::why_not_on(&layer).is_some() {
            return None;
        }
        let [old, new] = [before, now].map(|tree| self.blocks_of(tree));
        let old: HashMap<String, String> = old.into_iter().collect();
        let is_same_size = old.len() == new.len();
        let touched = new
            .iter()
            .filter(|(name, text)| old.get(name) != Some(text));
        let touched: Vec<_> = touched.map(|(name, _)| name).collect();
        let copies = self.trees_of(copied.iter().map(|limb| &**limb));
        let is_theirs = touched.iter().all(|part| copies.contains(*part));
        (is_same_size && !touched.is_empty() && is_theirs).then_some(layer)
    }
}

/// What a line sets.
fn target_name(line: &str) -> Option<&str> {
    line.split('=').next().map(str::trim)
}
