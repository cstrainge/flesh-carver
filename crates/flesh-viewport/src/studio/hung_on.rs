//! What sits on a limb and has no pose of its own, such as a spine, a horn or a claw. Whoever
//! poses a creature means the limb that carries it.

use flesh_kernel::{JointId, Turning};
use glam::Vec3;

use super::{Handle, Studio};

/// How long something hard on the side of a limb or on soft flesh gets before it is a limb of
/// its own, such as a leg or a wing. In sizes of the creature.
const LONG: f32 = 0.3;

impl Studio {
    /// What to pose when the flesh or the hard part that this bone is in gets pulled: the end
    /// of that bone, or of the solid piece it is in, or of what carries it.
    pub(super) fn carrier(&self, end: JointId, hit: Vec3) -> JointId {
        let body = &self.armature;
        let mut end = end;
        loop {
            // Each solid piece is as stiff as a stick, and turns where it starts.
            let first = body.solid_root(end);
            let start = first.unwrap_or_else(|| self.root_of_limb(end));
            let [Some(from), to] = body.bone_under(start) else {
                return self.last_of(end);
            };
            if !self.is_ornament(start) {
                return self.last_of(end);
            }
            // A solid piece goes by its name anywhere, soft flesh by the nearest bone.
            end = to.unwrap_or(from);
            if !body.is_solid(end) && to.is_none() {
                let limb = body.name(end).split('.').next().unwrap_or_default();
                end = self.end_beside(limb, hit).unwrap_or(end);
            }
        }
    }

    /// Whether the marker of a joint makes place for that of a limb which starts there. The end
    /// of a solid part never bends, and what goes on from there does.
    pub(super) fn gives_way_to(&self, host: JointId, limb: JointId) -> bool {
        let body = &self.armature;
        let ends = body.is_solid(host) && body.solid_piece(host).len() == 1;
        ends && !body.is_locked(limb) && body.turning(limb) != Turning::Free
    }

    fn last_of(&self, end: JointId) -> JointId {
        let body = &self.armature;
        let piece = body.solid_root(end).map(|first| body.solid_piece(first));
        piece.and_then(|piece| piece.last().copied()).unwrap_or(end)
    }

    fn root_of_limb(&self, joint: JointId) -> JointId {
        let body = &self.armature;
        let mut at = joint;
        while !body.is_sprout(at)
            && let Some(before) = body.parent_of(at)
        {
            at = before;
        }
        at
    }

    /// Whether the limb that starts here only decorates what it sits on.
    pub(super) fn is_ornament(&self, first: JointId) -> bool {
        let body = &self.armature;
        if !body.is_sprout(first) {
            return false;
        }
        let is_solid = body.solid_root(first) == Some(first);
        match body.turning(first) {
            // Something soft can still bend further out.
            Turning::Locked if is_solid => return true,
            Turning::Locked | Turning::Free if body.is_secondary(first) => return true,
            Turning::Free if is_solid => {}
            // Somebody gave it a way to turn, so it is there to turn.
            _ => return false,
        }
        let piece = body.solid_piece(first);
        let mut carried = piece.iter().flat_map(|joint| body.sprouts_on(*joint));
        if carried.any(|limb| !self.is_ornament(limb)) {
            return false;
        }
        let [Some(host), side] = body.bone_under(first) else {
            return false;
        };
        // One stick after the other, as in the leg of an insect or a machine.
        if side.is_none() && body.is_solid(host) && body.solid_piece(host).len() == 1 {
            return false;
        }
        let place = |joint| body.joint_at_rest(joint).position;
        let long: f32 = piece
            .windows(2)
            .map(|two| place(two[0]).distance(place(two[1])))
            .sum();
        long < LONG * self.size
    }

    /// The handle of the joint that a solid part swings from when it is pulled by its end.
    pub fn bend_of_solid(&self, handle: usize) -> Option<usize> {
        let joint = self.handles[handle].joint;
        // It goes by what starts at its end, if anything does.
        let host = self.armature.parent_of(joint)?;
        let is_end = self.gives_way_to(host, joint) || self.armature.is_solid(joint);
        let pivot = self.armature.swings_from(&self.pose, joint);
        self.handle_of(pivot.filter(|_| is_end)?)
    }

    /// The handle of a joint.
    pub(super) fn handle_of(&self, joint: JointId) -> Option<usize> {
        let handles = || self.handles.iter();
        let own = handles().position(|handle| handle.joint == joint);
        // Two joints in one place have one handle.
        own.or_else(|| {
            let all = self.armature.joints(&self.pose);
            let (_, at) = all.into_iter().find(|(other, _)| *other == joint)?;
            handles().position(|Handle { position, .. }| position.distance(at) < 1e-4)
        })
    }
}
