//! Laying hides on the skin, out of the artist's way.

use std::{
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread,
};

use flesh_kernel::{Field, Hide, Pelt};

use super::Studio;

/// The pelt that the creature wears, and the next one. Laying one can take seconds, so
/// that goes on beside everything else, and until it is done the old one stays on.
#[derive(Default)]
pub(crate) struct Wardrobe {
    worn: Option<Worn>,
    next: Option<Receiver<Worn>>,
}

/// A pelt, and what it was made for.
struct Worn {
    pelt: Option<Arc<Pelt>>,
    hides: Vec<Hide>,
    rest: Field,
}

impl Worn {
    fn new(rest: Field, hides: Vec<Hide>) -> Self {
        Self {
            pelt: Pelt::lay(&rest, &hides).map(Arc::new),
            hides,
            rest,
        }
    }

    fn is_for(&self, rest: &Field, hides: &[Hide]) -> bool {
        self.hides == hides && rest.is_still(&self.rest)
    }
}

impl Studio {
    /// Puts the pelt on flesh that has just been made, and starts on another if it is out
    /// of date.
    pub(super) fn wear_hide(&mut self) {
        let hides = self.armature.hides();
        if hides.is_empty() {
            self.wardrobe = Wardrobe::default();
            return;
        }
        let worn = self.wardrobe.worn.as_ref();
        self.flesh
            .set_hide(worn.and_then(|worn| worn.pelt.as_deref()));
        if self.wardrobe.next.is_some() {
            return;
        }
        let rest = self.armature.compile().expect("the armature is valid");
        if worn.is_some_and(|worn| worn.is_for(&rest, hides)) {
            return;
        }
        let hides = hides.to_vec();
        let (done, next) = channel();
        thread::spawn(move || {
            // Nobody listens anymore if the creature was put away.
            let _ = done.send(Worn::new(rest, hides));
        });
        self.wardrobe.next = Some(next);
    }

    /// Whether another pelt is being laid.
    pub fn is_laying(&self) -> bool {
        self.wardrobe.next.is_some()
    }

    /// Puts on the pelt that was being laid if it is done. Returns whether it was.
    pub fn change_hide(&mut self) -> bool {
        let next = self.wardrobe.next.as_ref();
        let Some(worn) = next.and_then(|next| next.try_recv().ok()) else {
            return false;
        };
        self.put_on(worn);
        true
    }

    /// Waits until the creature wears what it should.
    pub fn finish_hide(&mut self) {
        while let Some(next) = &self.wardrobe.next {
            let Ok(worn) = next.recv() else {
                self.wardrobe.next = None;
                return;
            };
            self.put_on(worn);
        }
    }

    fn put_on(&mut self, worn: Worn) {
        self.wardrobe.next = None;
        self.wardrobe.worn = Some(worn);
        // The body may have changed again since.
        self.wear_hide();
    }

    /// The pelt for the creature as it is now.
    pub(super) fn right_pelt(&self, rest: &Field) -> Option<Arc<Pelt>> {
        let hides = self.armature.hides();
        match &self.wardrobe.worn {
            Some(worn) if worn.is_for(rest, hides) => worn.pelt.clone(),
            _ => Pelt::lay(rest, hides).map(Arc::new),
        }
    }
}
