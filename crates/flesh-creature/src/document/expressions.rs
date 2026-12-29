//! What faces can do, in the creature's file.

use flesh_kernel::{Expression, Quat, Tug};
use flesh_syntax::Edit;

use super::{Called, Document, to_nearest, tuple};
use crate::body::place;
use crate::library::creatures;

impl Document {
    /// Adds an expression, or changes the one by that name. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns false, and leaves the creature as it was, if something else has that name or if
    /// it is not a name.
    pub fn set_expression(&mut self, expression: &Expression) -> bool {
        let name = &*expression.name;
        let creature = self.creature();
        let old = creature.parts.iter().find(|part| part.name == name);
        let kind = old.map(|part| part.kind.to_owned());
        let lines = expression_lines(expression);
        match kind.as_deref() {
            Some("expression") => self.set_lines("expression", name, Some(lines)),
            Some(_) => false,
            None if !is_name(name) => false,
            None => {
                self.cancel();
                let drag = self.start("");
                let is_added = self.add_block("expression", name, &lines).is_some()
                    && self.expression(name).is_some();
                if !is_added {
                    self.set_tree(drag.before.clone());
                }
                self.drag = Some(drag);
                is_added
            }
        }
    }

    fn expression(&self, name: &str) -> Option<Expression> {
        self.build().armature?.expression(name).cloned()
    }

    /// Takes out an expression with what it pulls at, as a drag that can still be cancelled.
    /// Returns false if there is none by that name, or if it is inherited.
    pub fn delete_expression(&mut self, name: &str) -> bool {
        self.cancel();
        let body = self.build().armature;
        if body
            .as_ref()
            .is_none_or(|body| body.expression(name).is_none())
        {
            return false;
        }
        let tugs = body.iter().flat_map(|body| body.tugs());
        let tugs: Vec<_> = tugs.filter(|tug| *tug.of == *name).collect();
        let drag = self.start("");
        let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name));
        let blocks = view.iter().flat_map(|view| view.primitives());
        let going = blocks.filter(|block| match (block.kind(), block.name()) {
            (Some("expression"), Some(own)) => own == name,
            (Some("tug"), Some(own)) => tugs.iter().any(|tug| *tug.name == *own),
            _ => false,
        });
        let edits = going.map(|block| Edit::remove(block.node())).collect();
        let tree = drag.before.apply(edits).ok();
        self.drag = Some(drag);
        tree.map(|tree| self.set_tree(tree));
        self.expression(name).is_none()
    }

    /// Gives an expression another name, as a drag that can still be cancelled. Returns false,
    /// and leaves the creature as it was, if that is taken or not a name.
    pub fn rename_expression(&mut self, old: &str, new: &str) -> bool {
        let is_taken = self.creature().parts.iter().any(|part| part.name == new);
        if is_taken || !is_name(new) {
            return false;
        }
        self.cancel();
        let Some(body) = self.build().armature else {
            return false;
        };
        let Some(expression) = body.expression(old) else {
            return false;
        };
        let drag = self.start("");
        let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name));
        let blocks = view.iter().flat_map(|view| view.primitives());
        let is_it = |kind, name| kind == Some("expression") && name == Some(old);
        let old_block = blocks.filter(|block| is_it(block.kind(), block.name()));
        let edits = old_block.map(|block| Edit::remove(block.node())).collect();
        let tree = drag.before.apply(edits).ok();
        tree.map(|tree| self.set_tree(tree));
        let lines = expression_lines(expression);
        let mut is_done = self.add_block("expression", new, &lines).is_some();
        for tug in body.tugs().iter().filter(|tug| *tug.of == *old) {
            let line = vec![("of", new.to_owned())];
            is_done &= self.write_lines("tug", &tug.name, Some(line));
        }
        is_done &= self.expression(old).is_none() && self.expression(new).is_some();
        if !is_done {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        is_done
    }

    /// Adds a pull at the skin, and returns its name. The one that it comes with does not
    /// matter. Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if it cannot be there.
    pub fn add_tug(&mut self, tug: &Tug, called: Called<'_>) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("tug", called)?;
        let drag = self.start("");
        let added = self.tug_lines(tug).and_then(|lines| {
            self.add_block("tug", &name, &lines)?;
            self.tug(&name)
        });
        if added.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        added.map(|_| name)
    }

    fn tug(&self, name: &str) -> Option<Tug> {
        let armature = self.build().armature?;
        let mut tugs = armature.tugs().iter();
        tugs.find(|tug| *tug.name == *name).cloned()
    }

    /// Changes a pull to `tug`, which has the same name, as a move in a drag. Returns false if
    /// there is no such pull.
    pub fn set_tug(&mut self, tug: &Tug) -> bool {
        let is_there = self.tug(&tug.name).is_some();
        let lines = is_there.then(|| self.tug_lines(tug)).flatten();
        self.set_lines("tug", &tug.name, lines)
    }

    /// Moves pulls to where the skin that they hold went, as a part of the drag that moved
    /// it. They stay on their bones.
    pub fn carry_tugs(&mut self, tugs: &[Tug]) -> bool {
        tugs.iter().all(|tug| {
            let lines = vec![
                ("at", tuple(tug.at)),
                ("reach", to_nearest(tug.reach, 1e3)),
                ("pull", tuple(tug.pull)),
            ];
            self.write_lines("tug", &tug.name, Some(lines))
        })
    }

    /// Takes out a pull, as a drag that can still be cancelled. Returns false if there is none
    /// by that name, or if it is inherited.
    pub fn delete_tug(&mut self, name: &str) -> bool {
        self.remove_part(name) && self.tug(name).is_none()
    }

    fn tug_lines(&mut self, tug: &Tug) -> Option<Vec<(&'static str, String)>> {
        let field = self.build().armature?.compile().ok()?;
        let drag = self.drag.take().unwrap_or_else(|| self.start(&tug.name));
        let seat = self.seat_on(&field, &drag, &tug.home, tug.along);
        self.drag = Some(drag);
        let (parent, ..) = seat?;
        Some(vec![
            ("of", tug.of.to_string()),
            ("parent", parent),
            ("at", tuple(tug.at)),
            ("reach", to_nearest(tug.reach, 1e3)),
            ("pull", tuple(tug.pull)),
        ])
    }
}

fn expression_lines(expression: &Expression) -> Vec<(&'static str, String)> {
    let openings = expression.openings.iter();
    let openings = openings.map(|(name, to)| format!("({name}, {})", to_nearest(*to, 1e3)));
    let bends = expression.bends.iter();
    let bends = bends.filter_map(|(joint, turn)| {
        let (limb, at) = place(joint)?;
        Some(format!("({limb}.points[{at}], {})", degrees(*turn)))
    });
    let list = |all: Vec<String>| format!("[{}]", all.join(", "));
    vec![
        ("open", list(openings.collect())),
        ("bend", list(bends.collect())),
    ]
}

/// A turn as its axis, which is as long as it turns.
fn degrees(turn: Quat) -> String {
    let turn = if turn.w < 0.0 { -turn } else { turn };
    let axis = turn.to_scaled_axis().to_array();
    let axis = axis.map(|x| to_nearest(x.to_degrees(), 1e1) + "deg");
    format!("({})", axis.join(", "))
}

fn is_name(text: &str) -> bool {
    let is_letter = |c: char| c.is_ascii_alphabetic() || c == '_';
    text.starts_with(is_letter) && text.chars().all(|c| is_letter(c) || c.is_ascii_digit())
}
