//! Ties the ends of limbs together, so that they move as one, like two hands that have grown
//! into a lump.

use std::sync::Arc;

use glam::{Quat, Vec3};

use crate::{
    Armature, JointId, Pose,
    pins::{Goal, PINNED, Rig, Target},
    reach::Pivot,
};

/// How much it matters that both ends lean the same way, compared with that they are in the
/// same place. Joints with limits cannot always do both.
const LEANS: f64 = 0.3;
/// How far from the middle of the lump that is measured, in thicknesses of the limbs.
const AROUND: f32 = 1.5;

impl Armature {
    /// Pairs of limbs whose ends are tied together, by name as in [`fuses`](Self::fuses).
    /// Both ends stay to each other as they are at rest.
    pub fn bonds(&self) -> &[[Arc<str>; 2]] {
        &self.bonds
    }

    pub fn is_bonded(&self, a: &str, b: &str) -> bool {
        let is_it = |[x, y]: &[Arc<str>; 2]| **x == *a && **y == *b || **x == *b && **y == *a;
        self.bonds.iter().any(is_it)
    }

    /// Ties the ends of two limbs together, or lets them go. Nothing happens if one of the
    /// limbs hangs on the other, or on itself.
    pub fn set_bonded(&mut self, a: &str, b: &str, is_bonded: bool) {
        self.bonds
            .retain(|[x, y]| !(**x == *a && **y == *b || **x == *b && **y == *a));
        if is_bonded && self.can_bond(a, b) {
            self.bonds.push([a.into(), b.into()]);
        }
    }

    /// Whether the ends of two limbs can move relative to each other, so that it makes sense
    /// to tie them together.
    pub fn can_bond(&self, a: &str, b: &str) -> bool {
        let (Some(a), Some(b)) = (self.end_of_limb(a), self.end_of_limb(b)) else {
            return false;
        };
        a != b && !self.is_beyond(a.0, b.0) && !self.is_beyond(b.0, a.0)
    }

    /// The last joint of a limb.
    pub fn end_of_limb(&self, limb: &str) -> Option<JointId> {
        let joints = (0..=self.count_limbs()).map(JointId);
        let is_on_it = |joint: &JointId| {
            !self.is_belly(*joint) && self.name(*joint).split('.').next() == Some(limb)
        };
        joints.filter(is_on_it).last()
    }

    /// The limbs at both ends of a tie that a joint is on the way to, if it moves only the
    /// first of them.
    pub fn bond_beyond(&self, joint: JointId) -> Option<&[Arc<str>; 2]> {
        self.bonds.iter().find(|bond| {
            let ends = bond.each_ref().map(|limb| self.end_of_limb(limb));
            let moves = ends
                .map(|end| end.is_some_and(|end| end == joint || self.is_beyond(joint.0, end.0)));
            moves[0] != moves[1]
        })
    }

    /// What keeps the tied ends together: the middle between them, and three spots around
    /// it for how they lean.
    pub(crate) fn bond_goals(&self) -> Vec<Goal> {
        let ends = self.bonds.iter().filter_map(|[a, b]| {
            let ends = [self.end_of_limb(a)?, self.end_of_limb(b)?];
            Some(ends.map(|end| (end.0, self.joint_at_rest(end))))
        });
        let goals = ends.flat_map(|[(a, from), (b, to)]| {
            let middle = from.position.midpoint(to.position);
            let around = AROUND * from.radius.max(to.radius).max(1e-3);
            let spots = Vec3::AXES.map(|way| (middle + around * way, LEANS * PINNED));
            let spots = std::iter::once((middle, PINNED)).chain(spots);
            let goals = spots.map(move |(spot, weight)| Goal {
                joint: a,
                off: spot - from.position,
                to: Target::Spot(b, spot - to.position),
                weight,
            });
            goals.collect::<Vec<_>>()
        });
        goals.collect()
    }

    /// How far the ends that are tied together are apart in a pose, compared with rest.
    pub fn bonds_apart(&self, pose: &Pose) -> f32 {
        let frames = self.frames(pose);
        let middles = self.bond_goals().into_iter().step_by(4);
        let apart = middles.map(|goal| goal.missing(&frames).length());
        apart.fold(0.0, f32::max)
    }

    /// Brings the ends that are tied together back to each other after joints were turned,
    /// with the smallest turns that do it and within the limits. What is pinned stays.
    /// `turned` is the joint that should stay as it is, if that is possible at all.
    pub fn closed(&self, pose: &Pose, turned: Option<JointId>) -> Pose {
        if self.bonds.is_empty() {
            return pose.clone();
        }
        let bonds = self.bond_goals();
        let frames = self.frames(pose);
        let close = 1e-4 * self.longest(&frames);
        let is_closed = |frames: &[(Vec3, Quat)]| {
            bonds
                .iter()
                .all(|goal| goal.missing(frames).length() < close)
        };
        if is_closed(&frames) {
            return pose.clone();
        }
        let settled = self.settled(pose);
        let pins = pose.pins().iter();
        let pins = pins.map(|pin| Goal::joint(pin.0, frames[pin.0].0, PINNED));
        let goals: Vec<_> = pins.chain(bonds.iter().copied()).collect();
        let mut pivots = Vec::new();
        for goal in &goals {
            self.add_way_in(&settled, &mut pivots, goal.joint, None);
            if let Target::Spot(other, _) = goal.to {
                self.add_way_in(&settled, &mut pivots, other, None);
            }
        }
        self.leave_trunk(&mut pivots, &bonds, Self::ROOT);
        let mut rig = Rig {
            pivots,
            floats: false,
        };
        if let Some(turned) = turned {
            let is_it = |pivot: &Pivot| pivot.index == turned.0 && pivot.ground.is_none();
            let held = rig.pivots.iter().position(is_it);
            let held = held.map(|i| rig.pivots.remove(i));
            let closed = self.meet(settled.clone(), &rig, &goals, Vec3::Z);
            let Some(held) = held.filter(|_| !is_closed(&self.frames(&closed))) else {
                return closed;
            };
            rig.pivots.push(held);
            return self.meet(closed, &rig, &goals, Vec3::Z);
        }
        self.meet(settled, &rig, &goals, Vec3::Z)
    }

    /// Takes out the joints that move both ends of every tie alike, such as those of the
    /// spine below two arms. They would only make the body lean for nothing. Those that
    /// the pulled joint turns with stay.
    pub(crate) fn leave_trunk(&self, pivots: &mut Vec<Pivot>, bonds: &[Goal], pulled: JointId) {
        let own: Vec<usize> = self
            .pivots(&Pose::default(), pulled)
            .iter()
            .map(|pivot| pivot.index)
            .collect();
        pivots.retain(|pivot| {
            let moves = |joint| self.is_beyond(pivot.index, joint);
            own.contains(&pivot.index)
                || bonds.iter().any(|bond| match bond.to {
                    Target::Spot(other, _) => moves(bond.joint) != moves(other),
                    Target::Place(_) => false,
                })
        });
    }

    /// Forgets the ties of limbs that are gone.
    pub(crate) fn prune_bonds(&mut self) {
        let mut bonds = std::mem::take(&mut self.bonds);
        bonds.retain(|[a, b]| self.can_bond(a, b));
        self.bonds = bonds;
    }
}
