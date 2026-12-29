//! Skins over whole bones, and their mouths, in the creature's file.

use std::sync::Arc;

use flesh_kernel::{Head, HeadMap, Mouth, Vec3};

use super::{Called, Document, Edit, eyes::color, last_line, own_block, to_nearest, tuple};

/// What a skin is stored as in files from before it had numbers of its own.
const OLD: [&str; 2] = ["shape", "pulls"];

impl Document {
    /// Puts one skin over a whole bone, and returns its name. The one that it comes with
    /// does not matter. Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if it cannot be there.
    pub fn add_head(&mut self, head: &Head, called: Called<'_>) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("head", called)?;
        let drag = self.start("");
        let field = self.build().armature?.compile().ok()?;
        let seat = self.seat_on(&field, &drag, &head.home, 1.0);
        let added = seat.and_then(|(parent, ..)| {
            let mut lines = vec![("parent", parent)];
            lines.extend(head_lines(head));
            self.add_block("head", &name, &lines)?;
            self.head(&name)
        });
        if added.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        added.map(|_| name)
    }

    fn head(&self, name: &str) -> Option<Head> {
        let armature = self.build().armature?;
        let mut heads = armature.heads().iter();
        heads.find(|head| *head.name == *name).cloned()
    }

    /// Gives a head another skin, as a move in a drag. Returns false if there is no such
    /// head, or if the file keeps it from changing.
    pub fn set_skin(&mut self, head: &str, to: &Arc<HeadMap>) -> bool {
        let written = self.set_lines("head", head, Some(skin_lines(to)));
        let old = own_block(self.tree(), &self.name, "head", head).map(|block| {
            let lines = OLD.iter().filter_map(|old| last_line(block, old));
            lines.map(|line| Edit::remove(line.node())).collect()
        });
        if let Some(tree) = old.and_then(|old: Vec<_>| self.tree().apply(old).ok()) {
            self.set_tree(tree);
        }
        let changed = self.head(head).is_some_and(|now| {
            let mut both = now.map.radii().iter().zip(to.radii());
            now.map.radii().len() == to.radii().len() && both.all(|(a, b)| (a - b).abs() < 1e-3)
        });
        self.keep_if(written && changed)
    }

    /// Gives a head the shape of another one, with its mouth, as a move in a drag. Returns
    /// false if there is no such head, or if the file keeps it from changing.
    pub fn set_head_shape(&mut self, name: &str, to: &Head) -> bool {
        if !self.set_skin(name, &to.map) {
            return false;
        }
        let lines = vec![
            ("overhang", list(&to.overhang, 1e4)),
            ("softness", to_nearest(to.softness, 1e3)),
        ];
        let written = self.set_lines("head", name, Some(lines));
        let changed = self.head(name).is_some_and(|now| {
            let mut both = now.overhang.iter().zip(&to.overhang);
            both.all(|(a, b)| (a - b).abs() < 1e-3)
        });
        let mouth = to.mouth.as_ref();
        self.keep_if(written && changed) && mouth.is_none_or(|mouth| self.set_mouth(name, mouth))
    }

    /// Gives a head this mouth, as a move in a drag. Returns false if there is no such head,
    /// or if the file keeps it from changing.
    pub fn set_mouth(&mut self, head: &str, mouth: &Mouth) -> bool {
        let mut lines = mouth_lines(mouth);
        let usual = mouth_lines(&Mouth::default());
        let old = self.head(head).and_then(|head| head.mouth);
        let old = old.map_or(Vec::new(), |old| mouth_lines(&old));
        // What is as usual needs no line, except for one that is there already. What stays is
        // not written again, or it would be rounded.
        if let Some(block) = own_block(self.tree(), &self.name, "head", head) {
            lines.retain(|line| {
                let is_there = last_line(block, line.0).is_some();
                let is_usual = usual.contains(line);
                match old.contains(line) {
                    true => !is_there && is_usual && SHORT.contains(&line.0),
                    false => !is_usual || is_there || SHORT.contains(&line.0),
                }
            });
        }
        let written = self.set_lines("head", head, Some(lines));
        let now = self.head(head).and_then(|head| head.mouth);
        let changed = now.is_some_and(|now| mouth_lines(&now) == mouth_lines(mouth));
        self.keep_if(written && changed)
    }

    /// Goes back to how it was before the drag if `is_done` is false.
    fn keep_if(&mut self, is_done: bool) -> bool {
        if !is_done && let Some(before) = self.drag.as_ref().map(|drag| drag.before.clone()) {
            self.set_tree(before);
        }
        is_done
    }
}

/// The lines that every mouth has in a file, whether they are as usual or not.
const SHORT: [&str; 7] = [
    "mouth_line",
    "mouth_corner",
    "mouth_open",
    "mouth_smile",
    "teeth_count",
    "teeth_length",
    "teeth_fangs",
];

/// All of a head but where it is. What goes without saying is left out.
pub(super) fn head_lines(head: &Head) -> Vec<(&'static str, String)> {
    let mut lines = skin_lines(&head.map);
    if head.overhang != Head::OVERHANG {
        lines.push(("overhang", list(&head.overhang, 1e4)));
    }
    if head.up != Vec3::Y {
        lines.push(("up", tuple(head.up)));
    }
    if head.softness != Head::SOFTNESS {
        lines.push(("softness", to_nearest(head.softness, 1e3)));
    }
    if let Some(mouth) = &head.mouth {
        let usual = mouth_lines(&Mouth::default());
        let own = mouth_lines(mouth).into_iter();
        lines.extend(own.filter(|line| SHORT.contains(&line.0) || !usual.contains(line)));
    }
    lines
}

fn list(numbers: &[f32], per_unit: f64) -> String {
    let numbers = numbers.iter().map(|number| to_nearest(*number, per_unit));
    format!("[{}]", numbers.collect::<Vec<_>>().join(", "))
}

/// A skin, with a line for each step from the back to the front.
fn skin_lines(map: &HeadMap) -> Vec<(&'static str, String)> {
    let rows = map.radii().chunks(map.spokes());
    let rows = rows.map(|row| format!("\n      {},", list(row, 1e4)));
    let skin = format!("[{}\n    ]", rows.collect::<String>());
    vec![("skin", skin), ("ends", list(&map.ends(), 1e4))]
}

/// A mouth as it is written in a head.
fn mouth_lines(mouth: &Mouth) -> Vec<(&'static str, String)> {
    // A list without numbers means nothing, so as many as there are go in.
    let bends = if mouth.bends == 0 { 1 } else { mouth.bends };
    let teeth = match mouth.shaped {
        0 => mouth.teeth.max(1),
        shaped => shaped,
    };
    // Teeth that are all as usual need only one number.
    let longer = |jaw: usize| {
        let teeth = &mouth.longer[jaw][..teeth];
        let is_usual = teeth.iter().all(|by| (by - 1.0).abs() < 5e-3);
        list(if is_usual { &[1.0] } else { teeth }, 1e2)
    };
    vec![
        ("mouth_hinge", list(&mouth.hinge.to_array(), 1e3)),
        ("mouth_line", to_nearest(mouth.line, 1e3)),
        ("mouth_corner", to_nearest(mouth.corner, 1e3)),
        ("mouth_open", to_nearest(mouth.open, 1e3)),
        ("mouth_stop", to_nearest(mouth.stop, 1e3)),
        ("mouth_smile", to_nearest(mouth.smile, 1e2)),
        ("mouth_lips", list(&mouth.lips[..bends], 1e4)),
        ("mouth_overbite", to_nearest(mouth.overbite, 1e2)),
        ("teeth_cross", to_nearest(mouth.cross, 1e2)),
        ("teeth_sockets", to_nearest(mouth.sockets, 1e2)),
        ("mouth_tongue", to_nearest(mouth.tongue, 1e2)),
        ("mouth_ridges", to_nearest(mouth.ridges, 1e2)),
        ("mouth_gullet", to_nearest(mouth.gullet, 1e2)),
        ("mouth_folds", to_nearest(mouth.folds, 1e2)),
        ("mouth_gums", to_nearest(mouth.gums, 1e3)),
        ("mouth_cheeks", to_nearest(mouth.cheeks, 1e3)),
        ("mouth_throat", to_nearest(mouth.throat, 1e3)),
        ("mouth_round", to_nearest(mouth.round_corners, 1e3)),
        ("mouth_full", to_nearest(mouth.full, 1e2)),
        ("mouth_color", color(mouth.color)),
        ("teeth_color", color(mouth.ivory)),
        ("teeth_count", mouth.teeth.to_string()),
        ("teeth_shaped", mouth.shaped.to_string()),
        ("teeth_length", to_nearest(mouth.long, 1e4)),
        ("teeth_thickness", to_nearest(mouth.thick, 1e2)),
        ("teeth_blunt", to_nearest(mouth.blunt, 1e2)),
        ("teeth_flat", to_nearest(mouth.flat, 1e2)),
        ("teeth_lean", to_nearest(mouth.lean, 1e2)),
        ("teeth_uneven", to_nearest(mouth.uneven, 1e2)),
        ("teeth_fangs", to_nearest(mouth.fangs, 1e2)),
        ("teeth_upper", longer(0)),
        ("teeth_lower", longer(1)),
    ]
}
