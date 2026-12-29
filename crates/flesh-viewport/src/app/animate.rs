//! Making the creature move, on a timeline with key poses.
//!
//! The creature is on [stage](Studio::stand) for as long as the timeline is open. Whatever works
//! on the creature itself takes it down from there, and [`App::back_on_stage`] puts it back.

use std::{sync::Arc, time::Duration};

use flesh_creature::MaskLabel;
use flesh_kernel::{Key, Move};

use super::App;
use crate::{
    Tool,
    desk::{Action, Timeline},
    studio::Ghost,
};

/// How long a move is that has no key yet.
const FRAMES: u32 = 48;

/// Where the timeline is. That stays while it is closed.
#[derive(Default)]
pub(super) struct Animate {
    /// Whether the window can show it. Without that, nobody could tell what a drag does.
    pub has_line: bool,
    pub is_on: bool,
    name: Option<Arc<str>>,
    frame: f32,
}

impl Animate {
    /// For another creature.
    pub fn forget(&mut self) {
        *self = Self {
            has_line: self.has_line,
            ..Self::default()
        };
    }
}

/// Whether an action goes with the creature being on stage. All others need it in its own pose.
pub(super) fn keeps_stage(action: &Action) -> bool {
    matches!(
        action,
        Action::Animate(_)
            | Action::PickMove(_)
            | Action::NewMove
            | Action::NameMove(_)
            | Action::DeleteMove
            | Action::LoopMove(_)
            | Action::MoveLength(_)
            | Action::GoToFrame(_)
            | Action::GoToKey { .. }
            | Action::SetKey
            | Action::Blink
            | Action::ShowWeight(_)
            | Action::TakeWeight
            | Action::DeleteKey(_)
            | Action::SlideKey { .. }
            | Action::Play
            | Action::Relax
            | Action::LookAtMe
            | Action::Express(..)
            | Action::OpenFace(..)
            | Action::OpenFaces { .. }
            | Action::Delete
            | Action::Deselect
            | Action::Save
            | Action::SaveAs
            | Action::Search(_)
            | Action::Ran(_)
            | Action::ShowBones(_)
            | Action::BoneStrength(_)
            | Action::ShowGround(_)
            | Action::ShowHelp(_)
            | Action::OpenHelp(_)
            | Action::Prefer(_)
            | Action::Latch(_)
            | Action::ParkLight(_)
            | Action::MoveLight
            | Action::ResetView
            | Action::Face(_)
            | Action::Spin(_)
            | Action::LookBack
    )
}

impl App {
    /// Tells it that the window shows a [`Timeline`], so that moves can be made.
    pub fn give_timeline(&mut self) {
        self.animate.has_line = true;
    }

    /// What to show of the move that is being made.
    pub(super) fn timeline(&self) -> Option<Timeline> {
        if !self.animate.is_on {
            return None;
        }
        let name = self.animate.name.clone()?;
        let it = self.studio.find_move(&name);
        Some(Timeline {
            names: self
                .studio
                .moves()
                .iter()
                .map(|it| it.name.clone())
                .collect(),
            frames: it.map_or(FRAMES, |it| it.frames),
            loops: it.is_none_or(|it| it.loops),
            keys: it.map_or(Vec::new(), |it| it.keys().iter().map(|k| k.frame).collect()),
            face_keys: it.map_or(Vec::new(), |it| {
                let only_face = |key: &&Key| key.stance.only.as_ref().is_some_and(|it| !it.body);
                let keys = it.keys().iter().filter(only_face);
                keys.map(|key| key.frame).collect()
            }),
            can_blink: self.studio.has_lids(),
            frame: self.animate.frame,
            worked_out: self.studio.take_done(),
            shows_weight: self.studio.shows_weight(),
            wants_elsewhere: self.studio.wants_elsewhere(),
            name,
        })
    }

    /// Where the weight is at the frame that shows, if it does.
    pub(super) fn weight_ghost(&self) -> Option<Ghost> {
        let is_on = self.animate.is_on && self.studio.shows_weight();
        is_on.then(|| self.studio.ghost(self.animate.frame))?
    }

    pub(super) fn set_animating(&mut self, on: bool) {
        self.stop_playing();
        if !on || !self.animate.has_line {
            self.animate.is_on = false;
            return;
        }
        if self.studio.is_shaping() || self.studio.shaped().is_some() {
            return self
                .say("Finish what you are making first. Press Done or Cancel on the right.");
        }
        if self.tool != Tool::Pose {
            self.do_action(Action::Pick(Tool::Pose));
        }
        self.animate.is_on = true;
    }

    /// Shows the move again after something took the creature down, and finds another one if
    /// that is gone.
    pub(super) fn back_on_stage(&mut self) {
        let is_shaping = self.studio.is_shaping() || self.studio.shaped().is_some();
        self.animate.is_on &= !is_shaping && self.choices.is_none();
        if !self.animate.is_on || self.studio.is_on_stage() || self.tuning.is_some() {
            return;
        }
        let known = self.animate.name.take();
        let has_none = self.studio.moves().is_empty();
        let known = known.filter(|name| has_none || self.studio.find_move(name).is_some());
        let first = || self.studio.moves().first().map(|it| it.name.clone());
        let name = known.or_else(first).unwrap_or_else(|| "move1".into());
        self.animate.name = Some(name);
        self.scrub_to(self.animate.frame.round() as u32);
    }

    /// Shows how loose things swing here once that is worked out.
    pub(super) fn tend_take(&mut self) {
        let is_free = self.drag.is_none() && self.tuning.is_none() && self.playing.is_none();
        if self.studio.tend_take() && is_free && self.animate.is_on {
            self.scrub_to(self.animate.frame.round() as u32);
        }
    }

    /// Stops playing and shows a frame, to work on it.
    fn scrub_to(&mut self, frame: u32) {
        self.playing = None;
        let Some(timeline) = self.timeline() else {
            return;
        };
        // The end of a loop is its start.
        let last = timeline.frames - u32::from(timeline.loops);
        let frame = frame.min(last);
        self.animate.frame = frame as f32;
        self.studio.stand(&timeline.name, frame);
        self.changed = true;
    }

    /// Stops what is playing. With the timeline, it stays where it is, to work on that frame.
    pub(super) fn pause(&mut self) {
        if !self.animate.is_on {
            self.stop_playing();
        } else if self.playing.is_some() {
            self.scrub_to(self.animate.frame.round() as u32);
        }
    }

    pub(super) fn toggle_move(&mut self) {
        if self.playing.is_some() {
            return self.pause();
        }
        let Some(timeline) = self.timeline() else {
            return;
        };
        if timeline.keys.len() < 2 {
            return self.say("Go to another frame and pose the creature there, then watch it go.");
        }
        self.message = None;
        self.studio.face_release();
        let is_over = !timeline.loops && self.animate.frame >= timeline.frames as f32;
        let from = if is_over { 0.0 } else { self.animate.frame };
        let before = Duration::from_secs_f32(from / Move::RATE);
        let now = self.now();
        self.playing = Some(now.checked_sub(before).unwrap_or(now));
    }

    /// Shows the move so many seconds after its start.
    pub(super) fn play_on(&mut self, seconds: f32) {
        let name = self.animate.name.clone();
        let Some(it) = name.and_then(|name| self.studio.find_move(&name).cloned()) else {
            self.playing = None;
            return;
        };
        let frame = seconds * Move::RATE;
        if !it.loops && frame >= it.frames as f32 {
            return self.scrub_to(it.frames);
        }
        self.animate.frame = it.wrap(frame);
        self.studio.perform(&it.name, self.animate.frame, seconds);
        self.changed = true;
    }

    pub(super) fn delete_key(&mut self, frame: u32) {
        let Some(timeline) = self.timeline() else {
            return;
        };
        if !timeline.keys.contains(&frame) {
            return self.say("There is no key at this frame.");
        }
        self.studio.change_move(&timeline.name, |it| {
            it.take_key(frame);
        });
        self.scrub_to(self.animate.frame.round() as u32);
    }

    pub(super) fn act_on_move(&mut self, action: Action) {
        if !self.animate.is_on {
            self.set_animating(true);
            self.back_on_stage();
        }
        let Some(timeline) = self.timeline() else {
            return;
        };
        let name = timeline.name.clone();
        let now = self.animate.frame.round() as u32;
        match action {
            Action::PickMove(name) => {
                self.animate.name = Some(name.into());
                self.scrub_to(0);
            }
            Action::NewMove => {
                self.animate.name = Some(self.studio.new_move());
                self.scrub_to(0);
            }
            Action::NameMove(text) => {
                let new = MaskLabel::name_from(&text);
                let new = new.filter(|new| self.studio.find_move(new).is_none());
                let Some(new) = new else {
                    return self.say("That name is taken, or has no letters in it.");
                };
                let new: Arc<str> = new.into();
                self.studio.change_move(&name, |it| it.name = new.clone());
                self.animate.name = Some(new);
                self.scrub_to(now);
            }
            Action::DeleteMove => {
                self.studio.delete_move(&name);
                self.stop_playing();
                self.animate.frame = 0.0;
            }
            Action::LoopMove(loops) => {
                self.studio.change_move(&name, |it| it.loops = loops);
                self.scrub_to(now);
            }
            Action::MoveLength(frames) => {
                // Keys never get lost beyond the end.
                let least = timeline.keys.last().map_or(1, |last| (*last).max(1));
                let frames = frames.clamp(least, Move::LONGEST);
                self.studio.change_move(&name, |it| it.frames = frames);
                self.scrub_to(now);
            }
            Action::GoToFrame(frame) => self.scrub_to(frame),
            Action::GoToKey { forward } => {
                let keys = &timeline.keys;
                let next = match forward {
                    true => keys.iter().find(|key| **key > now).or(keys.first()),
                    false => keys.iter().rev().find(|key| **key < now).or(keys.last()),
                };
                if let Some(next) = next {
                    self.scrub_to(*next);
                }
            }
            Action::SetKey => {
                self.pause();
                self.studio.set_key();
            }
            Action::Blink => {
                self.pause();
                if !self.studio.blink() {
                    self.say("There are no eyelids to blink with.");
                }
                self.changed = true;
            }
            Action::ShowWeight(shows) => {
                self.studio.show_weight(shows);
                self.changed = true;
            }
            Action::TakeWeight => {
                self.pause();
                if self.studio.take_weight() {
                    self.scrub_to(now);
                } else {
                    self.say("Its weight is fine where it is.");
                }
            }
            Action::DeleteKey(frame) => self.delete_key(frame),
            Action::SlideKey { from, to, copies } => {
                self.studio.change_move(&name, |it| {
                    let to = to.min(it.frames - u32::from(it.loops));
                    if let Some(stance) = it.key(from).cloned() {
                        if !copies {
                            it.take_key(from);
                        }
                        it.lay_key(to, stance);
                    }
                });
                self.scrub_to(to);
            }
            _ => {}
        }
    }
}
