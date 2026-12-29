//! A move with everything loose in it worked out, frame by frame.
//!
//! What swings now depends on all that came before. So a move is worked out once from its
//! start, at a steady pace, and what comes out is kept. Then it looks the same however fast
//! it is played, and wherever one jumps to.

use std::sync::Arc;

use glam::Vec3;

use crate::{
    Armature, Drift, Field, Floor, Joint, JointId, Move, Pose, Skin, Sway,
    memo::{Digest, Key},
};

/// Moments that are worked out in each frame. With fewer, fast moves look like jerks to
/// what is loose.
const PARTS: usize = 2;
/// A loop is under way for so many frames before its first one, so that its end leads into
/// its start. The slowest flesh has forgotten how it began by then.
const RUN_UP: i32 = 150;
/// Any other move begins with flesh that hangs still, which takes so many frames at most.
const HANG: i32 = 90;

/// A [`Move`] with everything loose in it worked out.
#[derive(Clone)]
pub struct Take {
    /// The move that it is of.
    of: Move,
    floor: Option<Floor>,
    body: Key,
    frames: Vec<Kept>,
    skin: Option<Skin>,
}

/// What is not where the bones alone would have it, at one frame.
#[derive(Clone)]
struct Kept {
    sway: Sway,
    skin: Option<Arc<[Vec3]>>,
}

impl Take {
    /// Whether anything about a body could swing or ripple. Without that, there is nothing to
    /// work out.
    pub fn has_any(armature: &Armature) -> bool {
        armature.jiggle() > 0.0 || Sway::has_any(armature)
    }

    /// Works a move out. `skin` can be one that was laid over this body before, which saves
    /// doing that again. After every frame it tells how much is done, from 0 to 1, and gives
    /// up if that returns false.
    ///
    /// Returns `None` then, and for a move without keys.
    pub fn work_out(
        armature: &Armature,
        of: &Move,
        floor: Option<&Floor>,
        skin: Option<Skin>,
        mut goes_on: impl FnMut(f32) -> bool,
    ) -> Option<Self> {
        let jiggle = armature.jiggle();
        let mut skin = match skin {
            _ if jiggle <= 0.0 => None,
            Some(skin) if skin.fits(armature, &armature.compile().ok()?) => Some(skin),
            _ => Some(Skin::new(armature, jiggle).ok()?),
        };
        if let Some(skin) = &mut skin {
            skin.set_jiggle(jiggle);
            skin.stop();
        }
        let has_loose_plates = Sway::has_loose_plates(armature);
        let mut sway = Sway::default();
        let seconds = 1.0 / (Move::RATE * PARTS as f32);
        // Returns whether anything still moves.
        let advance = |pose: &Pose, sway: &mut Sway, skin: &mut Option<Skin>| {
            let mut moves = sway.advance_limbs(armature, pose, seconds);
            if has_loose_plates {
                let body = armature.compile_swaying(pose, sway).ok()?;
                moves |= sway.advance_plates(armature, &body, seconds);
            }
            if let Some(skin) = skin {
                let body = armature.compile_swaying(pose, sway).ok()?;
                moves |= skin.advance(&body, seconds);
            }
            Some(moves)
        };

        let count = match of.loops {
            true => of.frames,
            false => of.frames + 1,
        } as i32;
        let before = if of.loops { RUN_UP } else { HANG };
        let all = (before + count) as f32;
        let pose_at = |frame: f32| {
            let mut pose = of.at(armature, floor, frame)?;
            pose.run(frame.max(0.0) / Move::RATE);
            Some(pose)
        };
        'start: for frame in -before..0 {
            for part in 0..PARTS {
                let at = frame as f32 + part as f32 / PARTS as f32;
                let pose = pose_at(if of.loops { at } else { 0.0 })?;
                let moves = advance(&pose, &mut sway, &mut skin)?;
                if !moves && !of.loops {
                    break 'start;
                }
            }
            if !goes_on((before + frame) as f32 / all) {
                return None;
            }
        }
        let mut frames = Vec::with_capacity(count as usize);
        for frame in 0..count {
            for part in 0..PARTS {
                // The last one is the frame itself.
                let back = (PARTS - 1 - part) as f32 / PARTS as f32;
                let at = frame as f32 - back;
                let at = if of.loops { at } else { at.max(0.0) };
                advance(&pose_at(at)?, &mut sway, &mut skin)?;
            }
            frames.push(Kept {
                sway: sway.clone(),
                skin: skin.as_ref().map(Skin::away),
            });
            if !goes_on((before + frame + 1) as f32 / all) {
                return None;
            }
        }
        Some(Self {
            of: of.clone(),
            floor: floor.copied(),
            body: body_key(armature),
            frames,
            skin,
        })
    }

    /// Whether it is still what comes out for this move on this floor.
    pub fn is_of(&self, of: &Move, floor: Option<&Floor>) -> bool {
        self.of == *of && self.floor.as_ref() == floor
    }

    /// Whether it is still what comes out for this body. That takes a moment to find out.
    pub fn fits(&self, armature: &Armature) -> bool {
        self.body == body_key(armature)
    }

    /// The skin that it was worked out with, to use it again.
    pub fn skin(&self) -> Option<&Skin> {
        self.skin.as_ref()
    }

    /// How limbs and plates swing at a frame, or somewhere between two.
    pub fn sway(&self, frame: f32) -> Sway {
        let ([a, b], part) = self.around(frame);
        a.sway.toward(&b.sway, part)
    }

    /// How far the skin is from where the bones have it at a frame, for the body as it is
    /// then, with its [sway](Self::sway).
    pub fn drift(&self, body: &Field, frame: f32) -> Option<Drift> {
        let ([a, b], part) = self.around(frame);
        let both = a.skin.as_ref()?.iter().zip(b.skin.as_ref()?.iter());
        let away: Vec<Vec3> = both.map(|(a, b)| a.lerp(*b, part)).collect();
        self.skin.as_ref()?.drift_of(body, &away)
    }

    /// How far the soft flesh around the bones to some joints is from where the bones have it at
    /// a frame, for the body as it is then, with its [sway](Self::sway). See
    /// [`Armature::lumps`].
    pub fn lumps(
        &self,
        armature: &Armature,
        body: &Field,
        joints: &[JointId],
        frame: f32,
    ) -> Vec<Vec3> {
        let drift = self.drift(body, frame);
        let (Some(skin), Some(drift)) = (&self.skin, drift) else {
            return vec![Vec3::ZERO; joints.len()];
        };
        let bones = joints.iter().map(|joint| {
            // A muscle on the bone divides it.
            let mut parts = vec![armature.name(*joint)];
            let mut before = armature.parent_of(*joint);
            while let Some(belly) = before.filter(|joint| armature.is_belly(*joint)) {
                parts.insert(0, armature.name(belly));
                before = armature.parent_of(belly);
            }
            parts
        });
        skin.lumps_in(body, &drift, &bones.collect::<Vec<_>>())
    }

    /// The frames before and after a moment, and how far it is from one to the other.
    fn around(&self, frame: f32) -> ([&Kept; 2], f32) {
        let frame = self.of.wrap(frame);
        let first = (frame as usize).min(self.frames.len() - 1);
        let next = match first + 1 {
            next if next < self.frames.len() => next,
            _ if self.of.loops => 0,
            _ => first,
        };
        let pair = [first, next].map(|i| &self.frames[i]);
        (pair, (frame - first as f32).clamp(0.0, 1.0))
    }
}

/// Stands for everything about a body that a take goes by.
fn body_key(armature: &Armature) -> Key {
    let mut digest = Digest::new();
    digest.numbers([armature.jiggle(), armature.fat(), armature.squish()]);
    if let Ok(body) = armature.compile() {
        for part in body.parts() {
            digest.put(&part.name);
            part.rest.digest(&mut digest);
        }
    }
    for (joint, at) in armature.joints(&Pose::default()) {
        let shape: Joint = armature.joint_at_rest(joint);
        let parent: Option<JointId> = armature.parent_of(joint);
        digest.put(armature.name(joint)).point(at).printed(&shape);
        digest.printed(&parent).put(armature.is_locked(joint));
    }
    for plate in armature.plates() {
        digest.printed(plate);
    }
    for head in armature.heads() {
        digest.printed(head);
    }
    digest.printed(&armature.expressions);
    digest.printed(&armature.tugs).printed(&armature.ties);
    digest.printed(&armature.beats).printed(&armature.bonds);
    digest.key()
}
