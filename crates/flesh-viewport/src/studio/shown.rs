//! The creature without what is on hidden edit layers.
//!
//! A part on a hidden layer is still in the file and in the armature, with its pose and all
//! that was sculpted on it, so nothing gets lost. There is only a second body without it, and
//! that is the one to look at, to touch and to export. Both wear the same clay.

use std::sync::Arc;

use flesh_kernel::{Armature, Clay, Drift, Field, Pelt, Pose, Press};

use super::Studio;

impl Studio {
    /// The creature in its current pose, without scars, and without what is on hidden edit
    /// layers.
    pub fn flesh(&self) -> &Field {
        self.shown.as_ref().unwrap_or(&self.flesh)
    }

    /// The armature without what is on hidden edit layers, such as for an export. Its joints
    /// have the same names as those of the [whole one](Self::armature), but not the same ids.
    pub fn shown_armature(&self) -> &Armature {
        let shown = self.document.as_ref().and_then(|document| document.shown());
        shown.unwrap_or(&self.armature)
    }

    /// The body for [`flesh`](Self::flesh) in this pose, without clay. `None` if all shows.
    pub(super) fn find_shown(&self, pose: &Pose) -> Option<Field> {
        let shown = self.document.as_ref()?.shown()?;
        let pose = pose.carried(&self.armature, shown);
        let flesh = shown.compile_posed(&pose).ok()?;
        Some(match self.is_in_bones() {
            true => shown.compile_bones(&pose, &flesh),
            false => flesh,
        })
    }

    pub(super) fn put_on_both(&mut self, put: impl Fn(&mut Field)) {
        self.seen.take();
        put(&mut self.flesh);
        if let Some(shown) = &mut self.shown {
            put(shown);
        }
    }

    pub(super) fn put_on_clay(&mut self, clay: Option<Arc<Clay>>) {
        self.put_on_both(|flesh| flesh.set_clay(clay.clone()));
    }

    pub(super) fn put_on_shells(&mut self, shells: &[Arc<Clay>]) {
        self.put_on_both(|flesh| flesh.set_shells(shells));
    }

    pub(super) fn put_on_drift(&mut self, drift: Option<&Arc<Drift>>) {
        self.put_on_both(|flesh| flesh.set_drift(drift.cloned()));
    }

    pub(super) fn put_on_press(&mut self, press: Option<&Arc<Press>>) {
        self.put_on_both(|flesh| flesh.set_press(press.cloned()));
    }

    pub(super) fn put_on_pelt(&mut self, pelt: Option<&Pelt>) {
        self.put_on_both(|flesh| flesh.set_hide(pelt));
    }

    /// Says for both which clay is stiff.
    pub(super) fn put_on_stiff(&mut self) {
        let stiff = self.stiff();
        self.put_on_both(|flesh| flesh.set_stiff(stiff.clone()));
    }

    pub(super) fn look_back(&mut self, is_back: bool) {
        self.put_on_both(|flesh| flesh.look_back(is_back));
    }
}
