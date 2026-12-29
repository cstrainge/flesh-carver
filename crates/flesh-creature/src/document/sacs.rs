//! Soft things inside of a body, in the creature's file.

use flesh_kernel::Sac;

use super::{Called, Document, to_nearest, tuple};

impl Document {
    /// Puts something soft in a limb, and returns its name. The one that it comes with does not
    /// matter. Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if it cannot be there.
    pub fn add_sac(&mut self, sac: &Sac, called: Called<'_>) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("sac", called)?;
        let drag = self.start("");
        let added = self.sac_lines(sac).and_then(|lines| {
            self.add_block("sac", &name, &lines)?;
            self.sac(&name)
        });
        if added.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        added.map(|_| name)
    }

    fn sac(&self, name: &str) -> Option<Sac> {
        let armature = self.build().armature?;
        let mut sacs = armature.sacs().iter();
        sacs.find(|sac| *sac.name == *name).cloned()
    }

    /// Changes one to `sac`, which has the same name, as a move in a drag. Returns false if
    /// there is none by that name.
    pub fn set_sac(&mut self, sac: &Sac) -> bool {
        let lines = self.sac(&sac.name).and_then(|old| {
            let old = self.sac_lines(&old)?;
            let mut lines = self.sac_lines(sac)?;
            // What stays is not written again, or it would be rounded.
            lines.retain(|line| !old.contains(line));
            Some(lines)
        });
        self.set_lines("sac", &sac.name, lines)
    }

    /// Takes one out, as a drag that can still be cancelled. Returns false if there is none by
    /// that name, or if it is inherited.
    pub fn delete_sac(&mut self, name: &str) -> bool {
        self.remove_part(name) && self.sac(name).is_none()
    }

    fn sac_lines(&mut self, sac: &Sac) -> Option<Vec<(&'static str, String)>> {
        let field = self.build().armature?.compile().ok()?;
        let drag = self.drag.take().unwrap_or_else(|| self.start(&sac.name));
        let seat = self.seat_on(&field, &drag, &sac.home, sac.along);
        self.drag = Some(drag);
        let (parent, ..) = seat?;
        Some(vec![
            ("parent", parent),
            ("at", tuple(sac.at)),
            ("size", tuple(sac.size)),
            ("full", to_nearest(sac.full, 1e3)),
        ])
    }
}
