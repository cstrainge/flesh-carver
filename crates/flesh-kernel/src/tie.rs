use std::sync::Arc;

use glam::{Quat, Vec3};

use crate::{Armature, ArmatureError, Beat, JointId, Pose, twin_name};

/// Less movement than this, in radians, is too little to teach a string with.
const NOTICEABLE: f32 = 0.12;
/// How far past what it was shown a string goes on, as a factor.
const OVERSHOOT: f32 = 1.6;
/// What counts as much as a turn of one radian when a plate moves: that many of these
/// per meter it slides.
const SLIDE_COUNTS: f32 = 8.0;

/// How far out a beat pushes a plate that was not shown anything, in thicknesses, when
/// it lies bare and when it is under the skin.
const HEAVE: [f32; 2] = [1.5, 0.4];
/// How much it inflates the skin over one that is under there.
const SWELL: f32 = 2.5;

/// A string that makes plates move when something else does.
#[derive(Clone, Debug, PartialEq)]
pub struct Tie {
    pub name: Arc<str>,
    /// What it listens to: a joint, a beat or another plate.
    pub from: Arc<str>,
    /// The plates that it pulls on. They all do the same, each in its own place, and
    /// mirrored on the other side of the body.
    pub to: Vec<Arc<str>>,
    /// How much. 1 is all the way, 0 not at all, and below that is the opposite.
    pub pull: f32,
    /// What it was shown. Without that, the plate goes along as if it were fixed to
    /// what the string listens to.
    pub lesson: Option<Lesson>,
    /// How much later than the one before it each plate hears a beat, in seconds.
    pub ripple: f32,
}

impl Tie {
    /// The furthest that a string can pull, either way.
    pub const MOST: f32 = 1.5;
    /// The slowest that a beat can crawl from plate to plate, in seconds.
    pub const SLOWEST_RIPPLE: f32 = 0.6;

    /// How many plates hear a beat before this one. Those on both sides of the body
    /// hear it together.
    fn step(&self, plate: &str) -> usize {
        let twin = twin_name(plate);
        let is_it = |to: &str| to == plate || Some(to) == twin.as_deref();
        let before = self.to.iter().take_while(|to| !is_it(to));
        let mut seen: Vec<&str> = Vec::new();
        for to in before {
            let twin = twin_name(to);
            if !seen.contains(&&**to) && !seen.iter().any(|name| Some(*name) == twin.as_deref()) {
                seen.push(to);
            }
        }
        seen.len()
    }

    fn pulls(&self, plate: &str) -> bool {
        self.to.iter().any(|to| &**to == plate)
    }
}

/// Where a plate belongs when the other end of its string does something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lesson {
    /// What the other end does then, as [`Armature::reading`] tells it.
    pub when: Vec3,
    pub shift: Shift,
}

/// How far a plate is from where it was put, all in its own frame. In a [`Lesson`] it is
/// for the right side of the body.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shift {
    /// Along the skin, in meters. The last component is not used.
    pub slide: Vec3,
    /// An axis as long as the angle, in radians.
    pub turn: Vec3,
    /// Out of the body, in thicknesses.
    pub rise: f32,
    /// How much more the skin around it inflates, in thicknesses.
    pub swell: f32,
}

impl Shift {
    pub(crate) fn plus(self, other: Self, times: f32) -> Self {
        Self {
            slide: self.slide + other.slide * times,
            turn: self.turn + other.turn * times,
            rise: self.rise + other.rise * times,
            swell: self.swell + other.swell * times,
        }
    }

    fn times(self, times: f32) -> Self {
        Self::default().plus(self, times)
    }

    /// The same on the other side of the body.
    fn mirrored(self) -> Self {
        Self {
            slide: self.slide * Vec3::new(-1.0, 1.0, 1.0),
            turn: self.turn * Vec3::new(1.0, -1.0, -1.0),
            rise: self.rise,
            swell: self.swell,
        }
    }

    /// From one side to the other, if the plate is on the left.
    fn sided(self, place: Place) -> Self {
        if place.is_left { self.mirrored() } else { self }
    }

    fn reading(self) -> Vec3 {
        let slide = self.slide * SLIDE_COUNTS;
        Vec3::new(
            slide.x + self.turn.x,
            slide.y + self.turn.y,
            self.turn.z + self.rise + self.swell,
        )
    }
}

/// Where a plate sits at rest.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    /// The joint whose turning carries its bone.
    pub carrier: usize,
    pub is_left: bool,
    pub is_buried: bool,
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

    /// The beats that strings can listen to.
    pub fn beats(&self) -> &[Beat] {
        &self.beats
    }

    pub fn add_beat(&mut self, beat: Beat) {
        self.beats.push(beat);
    }

    pub fn beat_mut(&mut self, name: &str) -> Option<&mut Beat> {
        self.beats.iter_mut().find(|beat| &*beat.name == name)
    }

    fn beat(&self, name: &str) -> Option<&Beat> {
        self.beats.iter().find(|beat| &*beat.name == name)
    }

    /// Adds a string. Returns false if one of its ends does not exist, if some of them
    /// are joined already, or if what it listens to moves with a plate already, so that
    /// they would chase each other in circles.
    pub fn add_tie(&mut self, tie: Tie) -> bool {
        let same = |old: &Tie| {
            old.name == tie.name || old.from == tie.from && tie.to.iter().any(|to| old.pulls(to))
        };
        let is_loop = |to: &Arc<str>| self.listens(&tie.from, to);
        let fits = !tie.to.is_empty()
            && tie.to.iter().all(|to| self.has_plate(to))
            && self.can_listen(&tie.from)
            && !self.ties.iter().any(same)
            && !tie.to.iter().any(is_loop);
        if fits {
            self.ties.push(tie);
        }
        fits
    }

    fn can_listen(&self, from: &str) -> bool {
        self.has_plate(from) || self.beat(from).is_some() || self.find(from).is_some()
    }

    pub fn tie_mut(&mut self, name: &str) -> Option<&mut Tie> {
        self.ties.iter_mut().find(|tie| &*tie.name == name)
    }

    /// Cuts a string, and forgets its beat if nothing else listens to that. Returns
    /// false if there is none by that name.
    pub fn remove_tie(&mut self, name: &str) -> bool {
        let before = self.ties.len();
        self.ties.retain(|tie| &*tie.name != name);
        self.prune_beats();
        self.ties.len() < before
    }

    /// Drops strings that have lost an end.
    pub(crate) fn prune_ties(&mut self) {
        let mut ties = std::mem::take(&mut self.ties);
        ties.retain_mut(|tie| {
            tie.to.retain(|to| self.has_plate(to));
            !tie.to.is_empty() && self.can_listen(&tie.from)
        });
        self.ties = ties;
        self.prune_beats();
    }

    fn prune_beats(&mut self) {
        let ties = &self.ties;
        self.beats
            .retain(|beat| ties.iter().any(|tie| tie.from == beat.name));
    }

    fn has_plate(&self, name: &str) -> bool {
        self.plates().iter().any(|plate| &*plate.name == name)
    }

    /// Whether a plate moves when `other` does, or is the same.
    fn listens(&self, plate: &str, other: &str) -> bool {
        let mut ties = self.ties.iter().filter(|tie| tie.pulls(plate));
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
        let ties = self.ties.iter().filter(|tie| tie.pulls(plate));
        let noticed = ties.map(|tie| {
            let (reading, _) = self.follow(tie, plate, pose, place, &places, &shifts);
            (reading.length(), tie)
        });
        let most = noticed
            .filter(|(noticed, _)| *noticed > NOTICEABLE)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        Ok(most.map(|(_, tie)| tie.name.clone()))
    }

    /// Shows a string where one of its plates belongs in this pose: shifted by `wanted`
    /// in all, with what its other strings do. The others on the string learn it too.
    /// Returns false if there is no such string or plate, or if what the string listens
    /// to does nothing in this pose.
    pub fn teach(
        &mut self,
        pose: &Pose,
        tie: &str,
        plate: &str,
        wanted: Shift,
    ) -> Result<bool, ArmatureError> {
        let places = self.places(pose)?;
        let shifts = self.shifts(pose, &places);
        let pupil = |t: &Tie| &*t.name == tie && t.pulls(plate);
        let Some(pupil) = self.ties.iter().position(pupil) else {
            return Ok(false);
        };
        let index = self.plates().iter().position(|p| &*p.name == plate);
        let Some(place) = index.and_then(|index| places[index]) else {
            return Ok(false);
        };
        let mut left = wanted;
        for (i, other) in self.ties.iter().enumerate() {
            if i != pupil && other.pulls(plate) {
                let (_, shift) = self.follow(other, plate, pose, place, &places, &shifts);
                left = left.plus(shift, -other.pull);
            }
        }
        let (when, _) = self.follow(&self.ties[pupil], plate, pose, place, &places, &shifts);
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
            shift: left.times(1.0 / tie.pull).sided(place),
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
                tie.pulls(&self.plates()[*i].name) && from.is_some_and(|from| !done[from])
            };
            !done[*i] && !self.ties.iter().any(waits)
        }) {
            if let Some(place) = places[next] {
                let name = &self.plates()[next].name;
                let ties = self.ties.iter().filter(|tie| tie.pulls(name));
                shifts[next] = ties.fold(Shift::default(), |sum, tie| {
                    let (_, shift) = self.follow(tie, name, pose, place, places, &shifts);
                    sum.plus(shift, tie.pull)
                });
            }
            done[next] = true;
        }
        shifts
    }

    /// What a string's other end does, and where that puts `plate`, which belongs at
    /// `place`, if it pulls all the way.
    fn follow(
        &self,
        tie: &Tie,
        plate: &str,
        pose: &Pose,
        place: Place,
        places: &[Option<Place>],
        shifts: &[Shift],
    ) -> (Vec3, Shift) {
        let other = self
            .plates()
            .iter()
            .position(|plate| plate.name == tie.from);
        let (reading, shift) = match (other, self.find(&tie.from)) {
            (Some(other), _) => {
                let shift = shifts[other];
                let shift = places[other].map_or(shift, |place| shift.sided(place));
                (shift.reading(), shift.sided(place))
            }
            (None, Some(joint)) => self.follow_joint(joint, pose, place),
            (None, None) => {
                let Some(beat) = self.beat(&tie.from) else {
                    return (Vec3::ZERO, Shift::default());
                };
                let step = tie.step(plate);
                let full = pose.rhythm.of(beat, step as f32 * tie.ripple);
                let shift = Shift {
                    rise: HEAVE[usize::from(place.is_buried)] * full,
                    swell: if place.is_buried { SWELL * full } else { 0.0 },
                    ..Shift::default()
                };
                (Vec3::X * full, shift)
            }
        };
        let Some(lesson) = tie.lesson else {
            return (reading, shift);
        };
        let known = lesson.when.length_squared().max(1e-6);
        let much = (reading.dot(lesson.when) / known).clamp(-OVERSHOOT, OVERSHOOT);
        (reading, lesson.shift.times(much).sided(place))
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
            swell: 0.0,
        };
        (reading, shift)
    }
}
