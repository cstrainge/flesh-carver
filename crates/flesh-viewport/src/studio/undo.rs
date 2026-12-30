//! All that was done to a creature, in order. This is the only place that knows it: whoever
//! changes the creature says so here, and nobody else can get at the list.

use std::mem;

use flesh_kernel::Scar;

use super::{Change, Studio};

/// What one Ctrl+Z takes back.
pub(crate) struct Step {
    /// No two steps ever have the same one, so it also tells the state after the step.
    id: u64,
    /// In the order in which they were done, or of an undone step the other way around.
    edits: Vec<Edit>,
}

enum Edit {
    Change(Box<Change>),
    /// All strokes from this one on were made.
    Made(usize),
    /// These strokes were taken back.
    Gone(Vec<Vec<Scar>>),
}

#[derive(Clone, Copy)]
enum Way {
    Back,
    Forth,
}

/// A state of the creature. It is the same one again after undo and redo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place(u64);

/// Where something began that is one step to undo when it is done.
pub(crate) struct Begun {
    place: Place,
    steps: usize,
    undone: Vec<Step>,
}

impl Begun {
    pub(crate) fn place(&self) -> Place {
        self.place
    }
}

pub(crate) struct History {
    done: Vec<Step>,
    /// The one that was undone last is at the end.
    undone: Vec<Step>,
    /// Where the creature is as in its file.
    saved: Option<Place>,
    /// The state before all steps.
    first: u64,
    last_id: u64,
}

impl History {
    pub(super) fn new() -> Self {
        Self {
            done: Vec::new(),
            undone: Vec::new(),
            saved: None,
            first: 0,
            last_id: 0,
        }
    }

    pub(crate) fn place(&self) -> Place {
        Place(self.done.last().map_or(self.first, |step| step.id))
    }

    /// How many steps there are to take back.
    pub(crate) fn steps(&self) -> usize {
        self.done.len()
    }

    pub(super) fn has_undone(&self) -> bool {
        !self.undone.is_empty()
    }

    pub(super) fn forget_undone(&mut self) {
        self.undone.clear();
    }

    /// The creature is in its file as it is now.
    pub(crate) fn mark_saved(&mut self) {
        self.saved = Some(self.place());
    }

    /// Whether the creature is at another place than when it was last saved. Undo and redo can
    /// lead back there, until something new is done before it.
    pub(crate) fn is_dirty(&self) -> bool {
        self.saved != Some(self.place())
    }

    /// Something changed that is not a step. No undo leads back to what is in the file.
    pub(super) fn lose_mark(&mut self) {
        self.saved = None;
    }

    /// Whether nothing but strokes was added so far.
    pub(super) fn is_all_strokes(&self) -> bool {
        let mut edits = self.done.iter().flat_map(|step| &step.edits);
        edits.all(|edit| matches!(edit, Edit::Made(_)))
    }

    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    fn push(&mut self, edits: Vec<Edit>) {
        self.undone.clear();
        let id = self.next_id();
        self.done.push(Step { id, edits });
    }

    /// Takes down a step, with what brings back the state before it.
    pub(super) fn did(&mut self, change: Change) {
        self.push(vec![Edit::Change(Box::new(change))]);
    }

    /// Takes down that all strokes from this one on were made, as one step. A mask that came by
    /// itself for them goes along.
    pub(super) fn did_strokes(&mut self, from: usize) {
        let is_first_mask = |step: &mut Step| match &*step.edits {
            [Edit::Change(change)] => matches!(**change, Change::FirstMask(_)),
            _ => false,
        };
        let mask = self.done.pop_if(is_first_mask);
        let mut edits = mask.map_or(Vec::new(), |step| step.edits);
        edits.push(Edit::Made(from));
        self.push(edits);
    }

    /// Changes the last step before anything else is done.
    pub(super) fn amend(&mut self, change: impl FnOnce(Change) -> Change) {
        let id = self.next_id();
        let Some(step) = self.done.last_mut() else {
            return;
        };
        if let Some(Edit::Change(last)) = step.edits.pop_if(|edit| matches!(edit, Edit::Change(_)))
        {
            step.edits.push(Edit::Change(Box::new(change(*last))));
            step.id = id;
        }
    }

    pub(crate) fn begin(&mut self) -> Begun {
        Begun {
            place: self.place(),
            steps: self.done.len(),
            undone: mem::take(&mut self.undone),
        }
    }

    /// Makes one step of all since then.
    pub(crate) fn commit(&mut self, begun: Begun) {
        if self.place() == begun.place {
            self.undone = begun.undone;
            return;
        }
        let steps = self.done.split_off(begun.steps.min(self.done.len()));
        let edits = steps.into_iter().flat_map(|step| step.edits).collect();
        self.push(edits);
    }

    /// Puts one change in the place of all steps after so many.
    pub(super) fn squash(&mut self, steps: usize, change: Change) {
        self.done.truncate(steps);
        self.did(change);
    }

    /// Forgets the steps since then. Whoever calls this has put the creature back.
    pub(super) fn forget(&mut self, begun: Begun) {
        self.done.truncate(begun.steps);
        self.undone = begun.undone;
    }

    /// Forgets the steps after so many. Whoever calls this has put the creature back.
    pub(super) fn forget_after(&mut self, steps: usize) {
        self.done.truncate(steps);
        self.undone.clear();
    }
}

impl Studio {
    /// Takes down a step to undo, with what brings back the state before it. Everything that
    /// was undone is forgotten.
    pub(super) fn did(&mut self, change: Change) {
        self.undo.did(change);
    }

    /// Whether [`undo`](Self::undo) would do anything.
    pub fn can_undo(&self) -> bool {
        self.undo.steps() > self.floor()
    }

    /// Whether [`redo`](Self::redo) would do anything.
    pub fn can_redo(&self) -> bool {
        self.undo.has_undone()
    }

    /// Which of all its states the creature is in.
    pub fn place(&self) -> Place {
        self.undo.place()
    }

    /// Takes back the latest step since the creature was opened.
    pub fn undo(&mut self) {
        if self.can_undo()
            && let Some(step) = self.undo.done.pop()
        {
            let step = self.turn_step(step, Way::Back);
            self.undo.undone.push(step);
        }
        self.find_stroke_again();
    }

    /// Repeats what was undone last.
    pub fn redo(&mut self) {
        if let Some(step) = self.undo.undone.pop() {
            let step = self.turn_step(step, Way::Forth);
            self.undo.done.push(step);
        }
        self.find_stroke_again();
    }

    /// Takes back all steps since then, as if they had never been done.
    pub(crate) fn roll_back(&mut self, begun: Begun) {
        while self.undo.steps() > begun.steps && self.can_undo() {
            self.undo();
        }
        self.undo.undone = begun.undone;
    }

    fn turn_step(&mut self, mut step: Step, way: Way) -> Step {
        let mut turned = Vec::with_capacity(step.edits.len());
        while let Some(edit) = step.edits.pop() {
            turned.push(self.turn(edit, way));
        }
        Step {
            id: step.id,
            edits: turned,
        }
    }

    /// Takes an edit back or repeats it, and returns what does the opposite.
    fn turn(&mut self, edit: Edit, way: Way) -> Edit {
        match edit {
            Edit::Change(change) => {
                let reshapes = change.reshapes();
                // Where the sliders stand tells how much of the strokes shows.
                if let Some(document) = self.document.as_mut().filter(|_| reshapes) {
                    match way {
                        Way::Back => document.undo(),
                        Way::Forth => document.redo(),
                    };
                }
                let change = self.swap(*change);
                if reshapes {
                    self.rebuild();
                }
                Edit::Change(Box::new(change))
            }
            Edit::Made(from) => {
                let strokes = self.strokes.split_off(from.min(self.strokes.len()));
                if let Some(stroke) = strokes.last() {
                    self.pick_mask_of(stroke);
                }
                self.repose();
                Edit::Gone(strokes)
            }
            Edit::Gone(strokes) => {
                if let Some(stroke) = strokes.first() {
                    self.pick_mask_of(stroke);
                }
                let from = self.strokes.len();
                self.strokes.extend(strokes);
                self.repose();
                Edit::Made(from)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Studio, shelf::Creature};

    fn bend(studio: &mut Studio, share: f32) {
        let joint = studio.handle_named("index.2").unwrap();
        assert!(studio.set_tone(joint, share));
        studio.drop_joint();
    }

    #[test]
    fn redo_leads_back_to_what_was_saved_until_something_new_is_done() {
        let mut studio = Creature::demo().studio;
        studio.set_clean();
        assert!(!studio.undo.is_dirty());
        bend(&mut studio, 0.2);
        assert!(studio.undo.is_dirty());
        bend(&mut studio, 0.4);
        studio.undo.mark_saved();
        assert!(!studio.undo.is_dirty());
        studio.undo();
        studio.undo();
        assert!(studio.undo.is_dirty());
        studio.redo();
        assert!(studio.undo.is_dirty());
        studio.redo();
        assert!(!studio.undo.is_dirty());

        // Something else is done before the place that was saved, so nothing leads there.
        studio.undo();
        bend(&mut studio, 0.6);
        assert!(studio.undo.is_dirty());
        studio.undo();
        studio.undo();
        assert!(studio.undo.is_dirty() && !studio.can_undo());
        studio.undo.mark_saved();
        assert!(!studio.undo.is_dirty());
    }

    #[test]
    fn what_is_done_in_one_go_is_one_step() {
        let mut studio = Creature::demo().studio;
        bend(&mut studio, 0.2);
        let (place, text) = (studio.place(), studio.contents());
        bend(&mut studio, 0.4);
        studio.undo();

        // Taken back, it was never there, and what was undone before can still come back.
        let begun = studio.undo.begin();
        bend(&mut studio, 0.6);
        bend(&mut studio, 0.8);
        studio.roll_back(begun);
        assert!(studio.place() == place && studio.can_redo());
        assert_eq!(studio.contents(), text);

        let begun = studio.undo.begin();
        bend(&mut studio, 0.6);
        bend(&mut studio, 0.8);
        studio.undo.commit(begun);
        let done = studio.contents();
        assert_eq!(studio.undo.steps(), 2);
        studio.undo();
        assert_eq!(studio.contents(), text);
        studio.redo();
        assert_eq!(studio.contents(), done);
    }
}
