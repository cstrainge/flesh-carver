use std::sync::Arc;

use glam::{Quat, Vec3};

use crate::{Armature, ArmatureError, JointId, Pose};

/// Less movement than this, in radians, is too little to teach a string with.
const NOTICEABLE: f32 = 0.12;
/// How far past what it was shown a string goes on, as a factor.
const OVERSHOOT: f32 = 1.6;
/// What counts as much as a turn of one radian when a plate moves: that many of these
/// per meter it slides.
const SLIDE_COUNTS: f32 = 8.0;

/// A string that makes a plate move when something else does.
#[derive(Clone, Debug, PartialEq)]
pub struct Tie {
    pub name: Arc<str>,
    /// What it listens to: a joint or another plate.
    pub from: Arc<str>,
    /// The plate that it pulls on.
    pub to: Arc<str>,
    /// How much. 1 is all the way, 0 not at all, and below that is the opposite.
    pub pull: f32,
    /// What it was shown. Without that, the plate goes along as if it were fixed to
    /// what the string listens to.
    pub lesson: Option<Lesson>,
}

impl Tie {
    /// The furthest that a string can pull, either way.
    pub const MOST: f32 = 1.5;
}

/// Where a plate belongs when the other end of its string does something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lesson {
    /// What the other end does then, as [`Armature::reading`] tells it.
    pub when: Vec3,
    pub shift: Shift,
}

/// How far a plate is from where it was put, all in its own frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shift {
    /// Along the skin, in meters. The last component is not used.
    pub slide: Vec3,
    /// An axis as long as the angle, in radians.
    pub turn: Vec3,
    /// Out of the body, in thicknesses.
    pub rise: f32,
}

impl Shift {
    fn plus(self, other: Self, times: f32) -> Self {
        Self {
            slide: self.slide + other.slide * times,
            turn: self.turn + other.turn * times,
            rise: self.rise + other.rise * times,
        }
    }

    fn times(self, times: f32) -> Self {
        Self::default().plus(self, times)
    }

    fn reading(self) -> Vec3 {
        let slide = self.slide * SLIDE_COUNTS;
        Vec3::new(
            slide.x + self.turn.x,
            slide.y + self.turn.y,
            self.turn.z + self.rise,
        )
    }
}

/// Where a plate sits at rest.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    /// The joint whose turning carries its bone.
    pub carrier: usize,
    pub middle: Vec3,
    /// From the plate's frame to the world.
    pub frame: Quat,
    /// From its middle to its farthest corner.
    pub reach: f32,
}

impl Armature {
    /// The strings on its plates.
    pub fn ties(&self) -> &[Tie] {
        &self.ties
    }

    /// Adds a string. Returns false if one of its ends does not exist, if the two are
    /// joined already, or if what it listens to moves with the plate already, so that
    /// they would chase each other in circles.
    pub fn add_tie(&mut self, tie: Tie) -> bool {
        let exists = |name: &str| self.has_plate(name) || self.find(name).is_some();
        let same = |old: &Tie| old.name == tie.name || old.from == tie.from && old.to == tie.to;
        let fits = self.has_plate(&tie.to)
            && exists(&tie.from)
            && !self.ties.iter().any(same)
            && !self.listens(&tie.from, &tie.to);
        if fits {
            self.ties.push(tie);
        }
        fits
    }

    pub fn tie_mut(&mut self, name: &str) -> Option<&mut Tie> {
        self.ties.iter_mut().find(|tie| &*tie.name == name)
    }

    /// Cuts a string. Returns false if there is none by that name.
    pub fn remove_tie(&mut self, name: &str) -> bool {
        let before = self.ties.len();
        self.ties.retain(|tie| &*tie.name != name);
        self.ties.len() < before
    }

    /// Drops strings that have lost an end.
    pub(crate) fn prune_ties(&mut self) {
        let mut ties = std::mem::take(&mut self.ties);
        ties.retain(|tie| {
            self.has_plate(&tie.to) && (self.has_plate(&tie.from) || self.find(&tie.from).is_some())
        });
        self.ties = ties;
    }

    fn has_plate(&self, name: &str) -> bool {
        self.plates().iter().any(|plate| &*plate.name == name)
    }

    /// Whether a plate moves when `other` does, or is the same.
    fn listens(&self, plate: &str, other: &str) -> bool {
        let mut ties = self.ties.iter().filter(|tie| &*tie.to == plate);
        plate == other || ties.any(|tie| self.listens(&tie.from, other))
    }

    /// How far a plate is from where it was put, in a pose. `None` if there is no such
    /// plate.
    pub fn shift(&self, pose: &Pose, plate: &str) -> Result<Option<Shift>, ArmatureError> {
        let places = self.places(pose)?;
        let index = self.plates().iter().position(|p| &*p.name == plate);
        Ok(index.map(|index| self.shifts(pose, &places)[index]))
    }

    /// The string that notices the pose most, of those that pull on a plate. It is the
    /// one to [`teach`](Self::teach).
    pub fn pupil(&self, pose: &Pose, plate: &str) -> Result<Option<Arc<str>>, ArmatureError> {
        let places = self.places(pose)?;
        let shifts = self.shifts(pose, &places);
        let index = self.plates().iter().position(|p| &*p.name == plate);
        let Some(place) = index.and_then(|index| places[index]) else {
            return Ok(None);
        };
        let ties = self.ties.iter().filter(|tie| &*tie.to == plate);
        let noticed = ties.map(|tie| {
            let (reading, _) = self.follow(tie, pose, place, &shifts);
            (reading.length(), tie)
        });
        let most = noticed
            .filter(|(noticed, _)| *noticed > NOTICEABLE)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        Ok(most.map(|(_, tie)| tie.name.clone()))
    }

    /// Shows a string where its plate belongs in this pose: shifted by `wanted` in all,
    /// with what its other strings do. Returns false if there is no such string, or if
    /// what it listens to does nothing in this pose.
    pub fn teach(&mut self, pose: &Pose, tie: &str, wanted: Shift) -> Result<bool, ArmatureError> {
        let places = self.places(pose)?;
        let shifts = self.shifts(pose, &places);
        let Some(pupil) = self.ties.iter().position(|t| &*t.name == tie) else {
            return Ok(false);
        };
        let to = self.ties[pupil].to.clone();
        let index = self.plates().iter().position(|p| p.name == to);
        let Some(place) = index.and_then(|index| places[index]) else {
            return Ok(false);
        };
        let mut left = wanted;
        for (i, other) in self.ties.iter().enumerate() {
            if i != pupil && other.to == to {
                let (_, shift) = self.follow(other, pose, place, &shifts);
                left = left.plus(shift, -other.pull);
            }
        }
        let (when, _) = self.follow(&self.ties[pupil], pose, place, &shifts);
        if when.length() < NOTICEABLE {
            return Ok(false);
        }
        let tie = &mut self.ties[pupil];
        // One that does not pull would have to be shown something endless.
        if tie.pull.abs() < 0.1 {
            tie.pull = 1.0;
        }
        tie.lesson = Some(Lesson {
            when,
            shift: left.times(1.0 / tie.pull),
        });
        Ok(true)
    }

    fn places(&self, pose: &Pose) -> Result<Vec<Option<Place>>, ArmatureError> {
        // Only the resting body matters, but it takes a field to find its skin.
        self.body(pose).map(|body| body.places)
    }

    /// How far each plate is from where it was put. `places` has one entry for each.
    pub(crate) fn shifts(&self, pose: &Pose, places: &[Option<Place>]) -> Vec<Shift> {
        let mut shifts = vec![Shift::default(); places.len()];
        let mut done = vec![false; places.len()];
        // Those that listen to other plates have to wait for them. There are no
        // circles, so every round gets at least one done.
        while let Some(next) = (0..places.len()).find(|i| {
            let waits = |tie: &Tie| {
                let from = self.plates().iter().position(|p| p.name == tie.from);
                tie.to == self.plates()[*i].name && from.is_some_and(|from| !done[from])
            };
            !done[*i] && !self.ties.iter().any(waits)
        }) {
            if let Some(place) = places[next] {
                let name = &self.plates()[next].name;
                let ties = self.ties.iter().filter(|tie| tie.to == *name);
                shifts[next] = ties.fold(Shift::default(), |sum, tie| {
                    let (_, shift) = self.follow(tie, pose, place, &shifts);
                    sum.plus(shift, tie.pull)
                });
            }
            done[next] = true;
        }
        shifts
    }

    /// What a string's other end does, and where that puts the plate at `place` if it
    /// pulls all the way.
    fn follow(&self, tie: &Tie, pose: &Pose, place: Place, shifts: &[Shift]) -> (Vec3, Shift) {
        let other = self
            .plates()
            .iter()
            .position(|plate| plate.name == tie.from);
        let (reading, shift) = match (other, self.find(&tie.from)) {
            (Some(other), _) => (shifts[other].reading(), shifts[other]),
            (None, Some(joint)) => self.follow_joint(joint, pose, place),
            (None, None) => return (Vec3::ZERO, Shift::default()),
        };
        let Some(lesson) = tie.lesson else {
            return (reading, shift);
        };
        let known = lesson.when.length_squared().max(1e-6);
        let much = (reading.dot(lesson.when) / known).clamp(-OVERSHOOT, OVERSHOOT);
        (reading, lesson.shift.times(much))
    }

    fn follow_joint(&self, joint: JointId, pose: &Pose, place: Place) -> (Vec3, Shift) {
        let frames = self.frames(pose);
        let at_rest = |index: usize| self.joint_at_rest(JointId(index)).position;
        let (home, turn) = frames[place.carrier];
        // A joint that carries the plate along turns it, not itself, against the rest
        // of the body. What stays behind is the bone before that joint.
        let carries = std::iter::successors(Some(place.carrier), |i| self.parent(*i))
            .any(|index| index == joint.0);
        let (from, pivot, moved) = if carries {
            let before = self.parent(joint.0);
            let before = before.map_or(Quat::IDENTITY, |before| frames[before].1);
            (before, at_rest(joint.0), frames[joint.0].0)
        } else {
            (frames[joint.0].1, at_rest(joint.0), frames[joint.0].0)
        };
        let back = turn.inverse();
        let mut relative = back * from;
        if relative.w < 0.0 {
            relative = -relative;
        }
        let reading = relative.to_scaled_axis();
        let there = moved + from * (place.middle - pivot);
        let there = at_rest(place.carrier) + back * (there - home);
        let into = place.frame.inverse();
        // The end of a long arm goes a long way. The plate gives in less and less, so
        // that it stays in the neighborhood.
        let slide = (into * (there - place.middle)).with_z(0.0);
        let slide = slide / (1.0 + slide.length() / place.reach.max(1e-6));
        let swivel = (into * reading).z;
        let shift = Shift {
            slide,
            turn: Vec3::Z * swivel,
            rise: 0.0,
        };
        (reading, shift)
    }
}
