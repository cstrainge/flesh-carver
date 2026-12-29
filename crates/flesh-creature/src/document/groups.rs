//! The groups that parts are exported in, each as a file of its own.

use flesh_syntax::{Edit, ast::AssignOp};

use super::{Document, creatures, last_line, own_block};

impl Document {
    /// Puts parts in the export group with this name, or in none. Joints stand for their
    /// limbs. All of them, or none if the file keeps one from changing. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel).
    pub fn set_export(&mut self, parts: &[&str], group: Option<&str>) -> bool {
        self.start_over();
        let named: Option<Vec<_>> = parts.iter().map(|part| self.kind_of(part)).collect();
        let done = named.is_some_and(|named| {
            named
                .iter()
                .all(|(kind, name)| self.put_in_group(kind, name, group))
        });
        let is_so = done && {
            let armature = self.build().armature;
            armature.is_some_and(|armature| {
                let mut parts = parts.iter();
                parts.all(|part| armature.export_layer(part) == group)
            })
        };
        if !is_so {
            self.cancel();
        }
        is_so
    }

    /// What the block of a part starts with. For a joint, it is the one of its limb.
    fn kind_of(&self, part: &str) -> Option<(String, String)> {
        let points = &self.body().points;
        if let Some(point) = points.iter().find(|point| point.joint == part) {
            return Some((point.kind.clone(), point.spline.clone()));
        }
        let creature = self.creature();
        let mut parts = creature.parts.iter();
        let part = parts.find(|other| other.name == part)?;
        Some((part.kind.to_owned(), part.name.to_owned()))
    }

    fn put_in_group(&mut self, kind: &str, name: &str, group: Option<&str>) -> bool {
        let tree = self.tree();
        let block = own_block(tree, &self.name, kind, name);
        let line = block.and_then(|block| last_line(block, "export"));
        let edit = match (group, block, line) {
            (None, _, Some(line)) => Some(Edit::remove(line.node())),
            // Whether that is enough shows once it is built.
            (None, _, None) => return true,
            (Some(group), _, Some(line)) if line.op() == Some(AssignOp::Set) => {
                line.value().and_then(|value| Edit::replace(value, group))
            }
            (Some(group), Some(block), _) => {
                Edit::add_line(block.node(), &format!("export = {group}"))
            }
            // It comes from a base. Only what is different goes in this file.
            (Some(group), None, _) => creatures(tree)
                .find(|c| c.name() == Some(&self.name))
                .and_then(|view| Edit::add_primitive(view, kind, name, &[("export", group)])),
        };
        let changed = edit.and_then(|edit| tree.apply(vec![edit]).ok());
        let is_done = changed.is_some();
        if let Some(tree) = changed {
            self.set_tree(tree);
        }
        is_done
    }
}
