//! Going on with a creature whose file was changed by hand.

use std::ops::Range;

use flesh_creature::Document;
use flesh_kernel::Floor;

use super::{Change, Studio, sliders::Whole};

/// A creature together with its file, to put back as one.
pub(super) struct Reread {
    whole: Whole,
    document: Option<Document>,
    is_mirrored: bool,
    floor: Option<Floor>,
    opened: usize,
    /// They count the strokes of this state.
    bundles: Vec<Range<usize>>,
}

impl Studio {
    /// Whether something else has written to the creature's file.
    pub fn is_changed_on_disk(&self) -> bool {
        let document = self.document.as_ref();
        document.is_some_and(Document::is_changed_on_disk)
    }

    /// Keeps the creature as it is. The next save replaces what is in the file now.
    pub fn overrule_disk(&mut self) {
        if let Some(document) = &mut self.document {
            document.overrule_disk();
        }
    }

    /// Takes the creature as it is in its file now, in one step to undo. Returns false if
    /// there is nothing to draw in it.
    pub(crate) fn reread(&mut self, document: Document) -> bool {
        self.stop_playing();
        self.drop_joint();
        let Some(fresh) = Self::lay_out(document) else {
            return false;
        };
        // What is there now has to know the new file, or it could not be saved after an undo.
        if let (Some(old), Some(new)) = (&mut self.document, &fresh.document) {
            old.stand_in_for(new);
        }
        let before = self.swap_file(fresh.into_file());
        self.changes
            .push((self.strokes.len(), Change::Reread(Box::new(before))));
        self.undone.clear();
        self.group.clear();
        self.forget_steps();
        self.repose();
        self.find_stroke_again();
        self.set_clean();
        true
    }

    fn into_file(self) -> Reread {
        Reread {
            whole: self.whole(),
            document: self.document,
            is_mirrored: self.mirror,
            floor: self.standing.set,
            opened: self.opened,
            bundles: self.bundles,
        }
    }

    /// Puts another state of the file on the table, and returns the current one.
    pub(super) fn swap_file(&mut self, mut to: Reread) -> Reread {
        if let (Some(new), Some(old)) = (&mut to.document, &self.document) {
            new.stand_in_for(old);
        }
        // It knows a joint by its number, and that may be another one now.
        self.last_turn = None;
        // These count the strokes of the other one.
        self.in_one.clear();
        Reread {
            whole: self.swap_whole(to.whole),
            document: std::mem::replace(&mut self.document, to.document),
            is_mirrored: std::mem::replace(&mut self.mirror, to.is_mirrored),
            floor: std::mem::replace(&mut self.standing.set, to.floor),
            opened: std::mem::replace(&mut self.opened, to.opened),
            bundles: std::mem::replace(&mut self.bundles, to.bundles),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const ARM: &str = include_str!("../../../../samples/arm.flesh");

    #[test]
    fn strokes_that_go_together_stay_with_their_file() {
        let read = || Document::create_with(Path::new("arm.flesh"), ARM).unwrap();
        let mut studio = Studio::open_quickly(read()).unwrap();
        studio.opened = 0;
        let count = studio.strokes.len();
        assert!(count >= 2);
        studio.bundles = std::iter::once(count - 2..count).collect();
        assert!(studio.reread(read()));
        assert!(studio.bundles.is_empty());
        studio.undo();
        assert_eq!(studio.strokes.len(), count);
        studio.undo();
        assert_eq!(studio.strokes.len(), count - 2, "both go at once");
        studio.redo();
        studio.redo();
        assert!(studio.bundles.is_empty() && studio.strokes.len() == count);
    }
}
