use std::sync::Arc;

use flesh_creature::Called;
use flesh_kernel::{Beat, Plate, PosedPlate, Shift, Tie, Vec3};

use super::{Body, Change, Studio};
use crate::{Dial, OrbitCamera, settings::FLOPPY};

/// How far a string sags, relative to its length.
const SAG: f32 = 0.12;
/// How far from the middle of a string the bead goes, relative to its length.
const BEAD_RUN: f32 = 0.38;
/// The bead of a string that looks shorter than this, in window heights, moves as if
/// the string was this long. Otherwise it could not be set with any care.
const SHORTEST: f32 = 0.15;
/// How hard a new string pulls.
const NEW_PULL: f32 = 0.7;
/// Beads closer to the middle than this snap to it.
const SNAP: f32 = 0.05;
/// A plate is swiveled by what is farther out than this, relative to its size.
const RIM: f32 = 0.62;
/// The furthest that a plate can be shown to come out or go in, in thicknesses.
const RISE: f32 = 3.0;

/// How fast a new beat goes, in seconds.
const NEW_PACE: f32 = 3.0;
/// How much later a new bunch hears its beat from plate to plate, in seconds.
const NEW_RIPPLE: f32 = 0.2;
/// Where the beats are in the image, in window heights: how high, and how far apart.
const BEATS: [f32; 2] = [0.375, 0.09];
/// A beat is this much bigger to the hand than a joint.
const BEAT_SIZE: f32 = 1.7;

/// A string as it hangs in the current pose.
#[derive(Clone, Debug, PartialEq)]
pub struct HungString {
    /// `None` for one that is still being pulled from somewhere.
    pub name: Option<Arc<str>>,
    /// Along the string, starting at the first plate that it moves.
    pub points: Vec<Vec3>,
    /// From there to the rest of the plates.
    pub bunch: Vec<Vec3>,
    pub bead: Option<Vec3>,
    pub pull: f32,
}

/// A beat to tie strings to, in front of the creature.
#[derive(Clone, Debug, PartialEq)]
pub struct HungBeat {
    pub name: Arc<str>,
    /// In the image.
    pub at: [f32; 2],
    /// How full it is now, from 0 to 1.
    pub full: f32,
    pub is_held: bool,
    /// Whether nothing listens to it yet.
    pub is_spare: bool,
}

/// What became of a string that was let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tied {
    /// All is well, or nothing was asked for.
    Fine,
    /// It is on a beat now, which is held at its fullest to show the plates where they
    /// belong then.
    Held,
    /// It was a drag that would have pulled a string with the key held.
    NeedsKey,
    /// There is no plate on it. Only plates can be pulled.
    NoPlate,
    /// A click on a beat that nothing listens to.
    Unheard,
    /// The two are tied already, or would pull each other in circles.
    Tangled,
}

/// What a string can be tied to.
#[derive(Clone, Debug, PartialEq)]
enum End {
    Plate(Arc<str>),
    Joint(Arc<str>),
    Beat(Arc<str>),
}

impl End {
    fn name(&self) -> &Arc<str> {
        let (Self::Plate(name) | Self::Joint(name) | Self::Beat(name)) = self;
        name
    }
}

/// A string in the hand, or a plate that is being shown where it belongs.
pub(super) struct StringGrab {
    before: Body,
    work: Work,
}

enum Work {
    /// A new string, from here to the pointer.
    Pull {
        from: End,
        to: Vec3,
        /// The plates that it has touched, in order. It catches on all of them.
        caught: Vec<Arc<str>>,
    },
    /// Something a string can start on was pressed, without the key that pulls one.
    Pick(End),
    Bead {
        tie: Tie,
        /// Where the pointer was at first.
        from: [f32; 2],
        /// Which way the bead moves, and how far for a pull of 1.
        way: [f32; 2],
        run: f32,
    },
    Teach {
        plate: Arc<str>,
        tie: Arc<str>,
        /// The last place of the pointer.
        at: [f32; 2],
        /// From the middle of the plate to where it is held, in the image.
        hold: [f32; 2],
        swivels: bool,
    },
    /// A dial changes something.
    Tune,
}

/// What a dial is for.
enum Knob {
    Rise,
    Swell,
    Ripple(Arc<str>),
    Every(Arc<str>),
    Nerves(Arc<str>),
    Loose,
}

impl Studio {
    /// Uses the string tool on what is here, in this order: slides the bead of a string,
    /// shows a plate where it belongs in this pose, or picks a plate or a heart. It never
    /// makes a string. `reach` is how close to a joint or bead counts as on it, in window
    /// heights. Returns false off the body.
    pub fn string_press(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.picked = None;
        self.picked_beat = None;
        let work = if let Some(tie) = self.bead_near(camera, at, reach) {
            self.picked = tie.to.first().cloned();
            self.slide_bead(camera, at, tie)
        } else {
            let Some(end) = self.end_near(camera, at, reach) else {
                return false;
            };
            self.pick_end(&end);
            let lesson = self.start_lesson(camera, at, &end);
            lesson.unwrap_or(Work::Pick(end))
        };
        self.take_hold(StringGrab {
            before: self.body(),
            work,
        });
        true
    }

    /// Pulls a new string from the plate, heart or joint that is here, whatever hangs on it
    /// already. Returns false off the body.
    pub fn string_pull(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.picked = None;
        self.picked_beat = None;
        let Some(from) = self.end_near(camera, at, reach) else {
            return false;
        };
        let Some(to) = self.end_place(&from, camera) else {
            return false;
        };
        self.pick_end(&from);
        let caught = self.picked.iter().cloned().collect();
        self.take_hold(StringGrab {
            before: self.body(),
            work: Work::Pull { from, to, caught },
        });
        true
    }

    fn pick_end(&mut self, end: &End) {
        match end {
            End::Plate(plate) => self.picked = Some(plate.clone()),
            End::Beat(beat) => self.picked_beat = Some(beat.clone()),
            End::Joint(_) => {}
        }
    }

    fn slide_bead(&self, camera: &OrbitCamera, at: [f32; 2], tie: Tie) -> Work {
        let points = self.hang(&tie, camera);
        let ends =
            [points.first(), points.last()].map(|p| camera.locate(*p.unwrap_or(&Vec3::ZERO)));
        let [dx, dy] = [ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]];
        let long = dx.hypot(dy);
        let way = if long > 1e-4 {
            [dx / long, dy / long]
        } else {
            [1.0, 0.0]
        };
        Work::Bead {
            tie,
            from: at,
            way,
            run: long.max(SHORTEST) * BEAD_RUN / Tie::MOST,
        }
    }

    /// Takes hold of a plate to show it where it belongs. There has to be a string on
    /// it that notices this pose.
    fn start_lesson(&self, camera: &OrbitCamera, at: [f32; 2], end: &End) -> Option<Work> {
        let End::Plate(name) = end else {
            return None;
        };
        let tie = self.armature.pupil(&self.pose, name).ok()??;
        let plate = self.flesh().plate(name)?;
        let middle = camera.locate(plate.origin);
        let held = on_plane(camera, at, plate.origin, plate.out())?;
        Some(Work::Teach {
            plate: name.clone(),
            tie,
            at,
            hold: [at[0] - middle[0], at[1] - middle[1]],
            swivels: held.distance(plate.origin) > RIM * plate.radius,
        })
    }

    /// Goes on with what [`string_press`](Self::string_press) started.
    pub fn string_drag(&mut self, camera: &OrbitCamera, to: [f32; 2]) {
        let Some(mut grab) = self.in_hand.take::<StringGrab>() else {
            return;
        };
        match &mut grab.work {
            Work::Pull {
                to: end, caught, ..
            } => {
                let [_, _, forward] = camera.axes();
                if let Some(at) = on_plane(camera, to, *end, forward) {
                    *end = at;
                }
                let plate = self.plate_near(camera, to);
                caught.extend(plate.filter(|plate| !caught.contains(plate)));
            }
            Work::Bead {
                tie,
                from,
                way,
                run,
            } => {
                let along = (to[0] - from[0]) * way[0] + (to[1] - from[1]) * way[1];
                let pull = (tie.pull + along / *run).clamp(-Tie::MOST, Tie::MOST);
                let pull = if pull.abs() < SNAP { 0.0 } else { pull };
                let tie = Tie {
                    pull,
                    ..tie.clone()
                };
                self.set_tie(&tie);
            }
            Work::Teach {
                plate,
                tie,
                at,
                hold,
                swivels,
            } => {
                let step = |studio: &Self| {
                    let posed = studio.flesh.plate(plate)?;
                    let shift = studio.armature.shift(&studio.pose, plate).ok()??;
                    if *swivels {
                        swiveled(camera, posed, shift, *at, to)
                    } else {
                        let middle = [to[0] - hold[0], to[1] - hold[1]];
                        slid(camera, posed, shift, middle)
                    }
                };
                if let Some(wanted) = step(self) {
                    self.teach(tie, plate, wanted);
                }
                *at = to;
            }
            Work::Pick(_) | Work::Tune => {}
        }
        self.take_hold(grab);
    }

    /// Whether a new string is being pulled. It needs every point of the way, to catch on
    /// the plates there.
    pub fn is_pulling_string(&self) -> bool {
        let grab = self.in_hand.get::<StringGrab>();
        grab.is_some_and(|grab| matches!(grab.work, Work::Pull { .. }))
    }

    /// Lets go. A new string is tied to the plates that it caught and to what is here,
    /// and a click on a beat holds it.
    pub fn string_release(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Tied {
        let Some(grab) = self.in_hand.take::<StringGrab>() else {
            return Tied::Fine;
        };
        if let Work::Pick(from) = &grab.work {
            return match (self.end_near(camera, at, reach), from) {
                (Some(end), _) if end != *from => Tied::NeedsKey,
                (Some(_), End::Beat(beat)) => self.toggle_beat(beat),
                (Some(_), _) => Tied::Fine,
                (None, _) => Tied::NeedsKey,
            };
        }
        let mut tied = Tied::Fine;
        if let Work::Pull { from, caught, .. } = &grab.work {
            let mut plates = caught.clone();
            let end = self.end_near(camera, at, reach);
            let is_click = end.as_ref() == Some(from);
            // The plates go along with a joint or a beat, whichever end that is on. If
            // there are only plates, they go along with the last.
            let source = match (from, end) {
                (End::Plate(_), None) => return Tied::Fine,
                (End::Plate(_), Some(End::Plate(_))) => match plates.pop() {
                    Some(last) if !plates.is_empty() => End::Plate(last),
                    _ => return Tied::Fine,
                },
                (End::Plate(_), Some(end)) => end,
                (End::Beat(beat), _) if plates.is_empty() && is_click => {
                    return self.toggle_beat(beat);
                }
                (_, None) if plates.is_empty() => return Tied::Fine,
                _ if plates.is_empty() && is_click => return Tied::Fine,
                _ => from.clone(),
            };
            if plates.is_empty() {
                return Tied::NoPlate;
            }
            let ties = self.armature.ties().iter();
            let old: Vec<_> = ties
                .filter(|tie| tie.from == *source.name())
                .flat_map(|tie| tie.to.iter())
                .collect();
            plates.retain(|plate| !old.contains(&plate));
            let picked = plates.first().cloned();
            let is_bunch = plates.len() > 1;
            let tie = Tie {
                name: "new".into(),
                from: source.name().clone(),
                to: plates,
                pull: NEW_PULL,
                lesson: None,
                ripple: if is_bunch { NEW_RIPPLE } else { 0.0 },
            };
            if tie.to.is_empty() || !self.add_tie(tie) {
                return Tied::Tangled;
            }
            self.picked = picked;
            self.picked_beat = None;
            if let End::Beat(beat) = &source {
                self.pose.hold(beat, true);
                tied = Tied::Held;
            }
            self.repose();
        }
        self.finish_strings(grab.before);
        tied
    }

    /// Holds a beat at its fullest, or lets it rest again.
    fn toggle_beat(&mut self, beat: &str) -> Tied {
        let mut beats = self.armature.beats().iter();
        if !beats.any(|known| &*known.name == beat) {
            return Tied::Unheard;
        }
        let is_held = self.pose.is_held(beat);
        self.pose.hold(beat, !is_held);
        self.repose();
        if is_held { Tied::Fine } else { Tied::Held }
    }

    /// Lets go of all the beats that are held.
    pub fn rest_beats(&mut self) {
        let beats = self.armature.beats();
        if beats.iter().any(|beat| self.pose.is_held(&beat.name)) {
            for beat in beats {
                self.pose.hold(&beat.name, false);
            }
            self.repose();
        }
    }

    /// The beats of the creature, and a spare one to tie something to.
    pub fn beats(&self) -> Vec<HungBeat> {
        let beats = self.armature.beats();
        let is_free = |name: &String| beats.iter().all(|beat| *beat.name != **name);
        let spare = (1..).map(|i| format!("beat{i}")).find(is_free);
        let middle = 0.5 * beats.len() as f32;
        let at = |i: usize| [(i as f32 - middle) * BEATS[1], BEATS[0]];
        let used = beats.iter().enumerate().map(|(i, beat)| HungBeat {
            name: beat.name.clone(),
            at: at(i),
            full: self.pose.fullness(beat),
            is_held: self.pose.is_held(&beat.name),
            is_spare: false,
        });
        let spare = spare.map(|name| HungBeat {
            name: name.into(),
            at: at(beats.len()),
            full: 0.0,
            is_held: false,
            is_spare: true,
        });
        used.chain(spare).collect()
    }

    /// The beat that is here, to pull a string from or to hold.
    pub fn beat_near(&self, at: [f32; 2], reach: f32) -> Option<Arc<str>> {
        let away = |beat: &HungBeat| (beat.at[0] - at[0]).hypot(beat.at[1] - at[1]);
        let mut beats = self.beats().into_iter();
        beats
            .find(|beat| away(beat) < BEAT_SIZE * reach)
            .map(|beat| beat.name)
    }

    /// Makes what was done to the strings one step to undo.
    fn finish_strings(&mut self, before: Body) {
        let is_same = self.armature.ties() == before.armature.ties()
            && self.armature.beats() == before.armature.beats()
            && self.armature.plates() == before.armature.plates();
        if is_same {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            return;
        }
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
        if let Some(document) = &mut self.document {
            document.release();
        }
    }

    /// Cuts a string. Returns false if there is none by that name, or if the
    /// creature's file inherits it.
    pub fn string_delete(&mut self, name: &str) -> bool {
        let before = self.body();
        let twin = self.other_string(name);
        if let Some(document) = &mut self.document {
            if !document.delete_tie(name) {
                document.cancel();
                return false;
            }
            if let Some(twin) = &twin {
                document.also(|document| document.delete_tie(twin));
            }
        }
        if !self.armature.remove_tie(name) {
            return false;
        }
        if let Some(twin) = &twin {
            self.armature.remove_tie(twin);
        }
        self.repose();
        self.finish_strings(before);
        true
    }

    /// All strings, and the one that is being pulled.
    pub fn strings(&self, camera: &OrbitCamera) -> Vec<HungString> {
        let plate = |name: &Arc<str>| self.flesh().plate(name).map(|plate| plate.origin);
        let mut hung: Vec<_> = self
            .armature
            .ties()
            .iter()
            .map(|tie| {
                let points = self.hang(tie, camera);
                HungString {
                    name: Some(tie.name.clone()),
                    bead: bead(&points, tie.pull),
                    points,
                    bunch: tie.to.iter().filter_map(plate).collect(),
                    pull: tie.pull,
                }
            })
            .filter(|string| !string.points.is_empty())
            .collect();
        if let Some(StringGrab {
            work: Work::Pull { from, to, caught },
            ..
        }) = self.in_hand.get::<StringGrab>()
        {
            let mut bunch: Vec<_> = caught.iter().filter_map(plate).collect();
            let points = match (from, bunch.first(), self.end_place(from, camera)) {
                (End::Plate(_), _, _) => sag(bunch.last().copied().unwrap_or(*to), *to, camera),
                (_, Some(first), Some(start)) => {
                    let points = sag(*first, start, camera);
                    bunch.push(*to);
                    points
                }
                (_, _, start) => sag(*to, start.unwrap_or(*to), camera),
            };
            hung.push(HungString {
                name: None,
                points,
                bunch,
                bead: None,
                pull: NEW_PULL,
            });
        }
        hung
    }

    /// The string that passes closest to a point of the image, if any is within `reach`.
    pub fn string_near(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<HungString> {
        let away = |string: &HungString| {
            let lines = [&string.points, &string.bunch];
            let gaps = lines
                .into_iter()
                .flat_map(|line| line.windows(2))
                .map(|ends| {
                    let [a, b] = [ends[0], ends[1]].map(|p| camera.locate(p));
                    gap(at, a, b)
                });
            gaps.fold(f32::INFINITY, f32::min)
        };
        let strings = self.strings(camera).into_iter();
        strings
            .map(|string| (away(&string), string))
            .filter(|(away, _)| *away <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, string)| string)
    }

    /// Whether there is a bead here to slide.
    pub fn is_on_bead(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.bead_near(camera, at, reach).is_some()
    }

    fn bead_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<Tie> {
        let ties = self.armature.ties().iter();
        ties.filter_map(|tie| {
            let [x, y] = camera.locate(bead(&self.hang(tie, camera), tie.pull)?);
            Some(((x - at[0]).hypot(y - at[1]), tie))
        })
        .filter(|(away, _)| *away <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, tie)| tie.clone())
    }

    /// What a string would be tied to here. Any flesh of a limb will do for its joint.
    fn end_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<End> {
        let joint = |handle: usize| {
            // A pose never turns the belly of a muscle, so the bone that it is on has to
            // do.
            let joint = self.handles[handle].joint;
            let parent = self.armature.parent_of(joint);
            let is_belly = self.armature.is_belly(joint);
            let joint = parent.filter(|_| is_belly).unwrap_or(joint);
            End::Joint(self.armature.name(joint).into())
        };
        let ray = camera.ray(at[0], at[1]);
        self.beat_near(at, reach)
            .map(End::Beat)
            .or_else(|| self.handle_near(camera, at, reach).map(joint))
            .or_else(|| self.plate_near(camera, at).map(End::Plate))
            .or_else(|| self.handle_under(camera.eye(), ray, false).map(joint))
    }

    fn end_place(&self, end: &End, camera: &OrbitCamera) -> Option<Vec3> {
        match end {
            End::Plate(name) => self.flesh().plate(name).map(|plate| plate.origin),
            End::Joint(name) => {
                let joint = self.armature.find(name)?;
                let joints = self.armature.joints(&self.pose);
                let found = joints.into_iter().find(|(other, _)| *other == joint);
                found.map(|(_, at)| at)
            }
            End::Beat(name) => {
                let beat = self.beats().into_iter().find(|beat| beat.name == *name)?;
                let [_, _, forward] = camera.axes();
                on_plane(camera, beat.at, camera.target, forward)
            }
        }
    }

    /// The way a string hangs from its plate to what it listens to. Empty if either is
    /// gone.
    fn hang(&self, tie: &Tie, camera: &OrbitCamera) -> Vec<Vec3> {
        let ends = [End::Plate, End::Joint, End::Beat].map(|end| end(tie.from.clone()));
        let from = ends.iter().find_map(|end| self.end_place(end, camera));
        let to = tie.to.first().and_then(|to| self.flesh().plate(to));
        let to = to.map(|plate| plate.origin);
        match (to, from) {
            (Some(to), Some(from)) => sag(to, from, camera),
            _ => Vec::new(),
        }
    }

    /// Where the picked plate goes with its strings, if there is one that can learn
    /// something in this pose.
    fn pupil(&self) -> Option<(Arc<str>, Shift)> {
        let plate = self.picked.as_deref()?;
        let tie = self.armature.pupil(&self.pose, plate).ok()??;
        let shift = self.armature.shift(&self.pose, plate).ok()??;
        Some((tie, shift))
    }

    /// What the dials are for: the beat that was picked, or how the picked plate moves.
    fn knobs(&self) -> Vec<(Knob, Dial)> {
        let mut knobs = Vec::new();
        // While it plays, a plate is never where it could be shown something.
        if self.resting.is_none()
            && let Some((_, shift)) = self.pupil()
        {
            let rise = dial("Sink or rise", shift.rise, [-RISE, RISE]);
            knobs.push((Knob::Rise, rise));
            let most = Plate::FULLEST;
            let swell = dial("Swell", shift.swell, [-most, most]);
            knobs.push((Knob::Swell, swell));
        }
        let picked = self.picked.as_ref();
        let ties = self.armature.ties().iter();
        let ties = ties.filter(|tie| {
            Some(&tie.from) == self.picked_beat.as_ref()
                || picked.is_some_and(|plate| tie.to.contains(plate))
        });
        for beat in self.armature.beats() {
            let ties: Vec<_> = ties.clone().filter(|tie| tie.from == beat.name).collect();
            for tie in ties.iter().filter(|tie| tie.to.len() > 1) {
                let ripple = dial("Ripple", tie.ripple, [0.0, Tie::SLOWEST_RIPPLE]);
                knobs.push((Knob::Ripple(tie.name.clone()), ripple));
            }
            if !ties.is_empty() {
                let every = dial("Slower", beat.every, Beat::PACE);
                knobs.push((Knob::Every(beat.name.clone()), every));
                let nerves = dial("Nerves", beat.nerves, [0.0, 1.0]);
                knobs.push((Knob::Nerves(beat.name.clone()), nerves));
            }
        }
        if let Some(plate) = picked.and_then(|name| self.plate_named(name)) {
            knobs.push((Knob::Loose, dial(FLOPPY, plate.loose, [0.0, 1.0])));
        }
        knobs
    }

    /// What can be tuned about the plate or beat that was picked last.
    pub fn string_dials(&self) -> Vec<Dial> {
        self.knobs().into_iter().map(|(_, dial)| dial).collect()
    }

    /// The picked plate and those that share a string with it.
    fn bunch(&self) -> Vec<Arc<str>> {
        let Some(picked) = &self.picked else {
            return Vec::new();
        };
        let ties = self.armature.ties().iter();
        let ties = ties.filter(|tie| tie.to.contains(picked));
        let mut bunch: Vec<_> = ties.flat_map(|tie| tie.to.iter().cloned()).collect();
        bunch.push(picked.clone());
        bunch.sort();
        bunch.dedup();
        bunch
    }

    /// Turns a dial. Finish with
    /// [`finish_string_dial`](Self::finish_string_dial).
    pub fn set_string_dial(&mut self, index: usize, value: f32) {
        let Some((knob, dial)) = self.knobs().into_iter().nth(index) else {
            return;
        };
        if !self.in_hand.has::<StringGrab>() {
            self.take_hold(StringGrab {
                before: self.body(),
                work: Work::Tune,
            });
        }
        let value = value.clamp(dial.range[0], dial.range[1]);
        match knob {
            Knob::Rise | Knob::Swell => {
                if let (Some((tie, mut shift)), Some(plate)) = (self.pupil(), self.picked.clone()) {
                    match knob {
                        Knob::Rise => shift.rise = value,
                        _ => shift.swell = value,
                    }
                    self.teach(&tie, &plate, shift);
                }
            }
            Knob::Ripple(name) => {
                let tie = self.armature.ties().iter().find(|tie| tie.name == name);
                if let Some(mut tie) = tie.cloned() {
                    tie.ripple = value;
                    self.set_tie(&tie);
                }
            }
            Knob::Every(name) => self.tune_beat(&name, |beat| beat.every = value),
            Knob::Nerves(name) => self.tune_beat(&name, |beat| beat.nerves = value),
            Knob::Loose => {
                let bunch = self.bunch();
                let plates = self.armature.plates().iter();
                let plates = plates.filter(|plate| bunch.contains(&plate.name));
                let loose = |plate: &Plate| Plate {
                    loose: value,
                    ..plate.clone()
                };
                let plates: Vec<_> = plates.map(loose).collect();
                self.set_plates(plates);
            }
        }
    }

    pub fn finish_string_dial(&mut self) {
        if let Some(grab) = self.in_hand.take::<StringGrab>() {
            self.finish_strings(grab.before);
        }
    }

    /// Whether dragging this plate shows it where it belongs in this pose.
    pub fn can_teach(&self, plate: &str) -> bool {
        matches!(self.armature.pupil(&self.pose, plate), Ok(Some(_)))
    }

    fn teach(&mut self, tie: &str, plate: &str, wanted: Shift) {
        let mut taught = self.armature.clone();
        if let Ok(true) = taught.teach(&self.pose, tie, plate, wanted)
            && let Some(tie) = taught.tie_mut(tie)
        {
            self.set_tie(tie);
        }
    }

    /// Brings the body up to date with a changed string.
    fn set_tie(&mut self, tie: &Tie) {
        let twin = self.retied(tie);
        if let Some(document) = &mut self.document {
            if !document.set_tie(tie) {
                return;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_tie(&twin));
            }
            self.reload();
        } else if let Some(old) = self.armature.tie_mut(&tie.name) {
            *old = tie.clone();
        }
        self.repose();
    }

    fn tune_beat(&mut self, name: &str, tune: impl FnOnce(&mut Beat)) {
        let Some(beat) = self.armature.beat_mut(name) else {
            return;
        };
        tune(beat);
        let beat = beat.clone();
        if let Some(document) = &mut self.document {
            document.set_beat(&beat);
            self.reload();
        }
        self.repose();
    }

    /// Takes over the body from the file.
    fn reload(&mut self) {
        let document = self.document.as_ref();
        if let Some(armature) = document.and_then(|document| document.build().armature) {
            self.armature = armature;
        }
    }

    /// Ties a new string under a name of its own. If it listens to the spare beat, the
    /// creature gets that one too.
    fn add_tie(&mut self, mut tie: Tie) -> bool {
        let mut beats = self.beats().into_iter();
        let is_new = beats.any(|beat| beat.is_spare && beat.name == tie.from);
        let beat = is_new.then(|| Beat {
            name: tie.from.clone(),
            every: NEW_PACE,
            nerves: 0.0,
        });
        let (tied, called, twin) = self.tie_and_twin(tie);
        tie = tied;
        if let Some(document) = &mut self.document {
            let added = document.add_tie(&tie, beat.as_ref(), called);
            if let (Some(name), Some(twin)) = (&added, twin) {
                document.also(|document| document.add_tie(&twin, None, Called::TwinOf(name)));
            }
            let armature = added.and_then(|_| document.build().armature);
            let Some(armature) = armature else {
                document.cancel();
                return false;
            };
            self.armature = armature;
            return true;
        }
        let ties = self.armature.ties();
        let is_free = |name: &String| ties.iter().all(|tie| *tie.name != **name);
        let names = (1..).map(|i| format!("string{i}"));
        tie.name = names.into_iter().find(is_free).unwrap_or_default().into();
        beat.into_iter()
            .for_each(|beat| self.armature.add_beat(beat));
        self.armature.add_tie(tie)
    }
}

fn dial(label: &str, value: f32, range: [f32; 2]) -> Dial {
    Dial {
        label: label.to_owned(),
        value,
        range,
    }
}

/// A string between two points, hanging down a little in the image.
fn sag(a: Vec3, b: Vec3, camera: &OrbitCamera) -> Vec<Vec3> {
    const PIECES: usize = 16;
    let [_, up, _] = camera.axes();
    let low = -up * SAG * a.distance(b);
    let at = |i| {
        let t = i as f32 / PIECES as f32;
        a.lerp(b, t) + low * 4.0 * t * (1.0 - t)
    };
    (0..=PIECES).map(at).collect()
}

/// Where the bead is on a string. In the middle it does nothing, and it goes toward
/// what the plate follows.
fn bead(points: &[Vec3], pull: f32) -> Option<Vec3> {
    let last = points.len().checked_sub(1)?;
    let t = (0.5 + pull / Tie::MOST * BEAD_RUN) * last as f32;
    let i = (t as usize).min(last.checked_sub(1)?);
    Some(points[i].lerp(points[i + 1], t - i as f32))
}

/// The distance from a point to a line between two others.
fn gap([x, y]: [f32; 2], [ax, ay]: [f32; 2], [bx, by]: [f32; 2]) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let along = ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1e-12);
    let t = along.clamp(0.0, 1.0);
    (ax + dx * t - x).hypot(ay + dy * t - y)
}

/// The point of a plane that shows up at `at`.
fn on_plane(camera: &OrbitCamera, at: [f32; 2], point: Vec3, normal: Vec3) -> Option<Vec3> {
    let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
    let t = (point - eye).dot(normal) / ray.dot(normal);
    (t.is_finite() && t > 0.0).then(|| eye + ray * t)
}

/// The shift that brings the middle of a plate toward a point of the image.
fn slid(camera: &OrbitCamera, plate: &PosedPlate, shift: Shift, to: [f32; 2]) -> Option<Shift> {
    let [_, _, forward] = camera.axes();
    let wanted = on_plane(camera, to, plate.origin, forward)?;
    // It slides along the axes it had before it was swiveled.
    let axes = plate.turn * flesh_kernel::Quat::from_scaled_axis(shift.turn).inverse();
    let step = axes.inverse() * (wanted - plate.origin);
    Some(Shift {
        slide: shift.slide + step.with_z(0.0),
        ..shift
    })
}

/// The shift that turns a plate on the spot with the pointer.
fn swiveled(
    camera: &OrbitCamera,
    plate: &PosedPlate,
    shift: Shift,
    from: [f32; 2],
    to: [f32; 2],
) -> Option<Shift> {
    let arm = |at| {
        let held = on_plane(camera, at, plate.origin, plate.out())?;
        let arm = plate.turn.inverse() * (held - plate.origin);
        Some(arm.y.atan2(arm.x))
    };
    let angle = arm(to)? - arm(from)?;
    // The short way around.
    let angle = angle.sin().atan2(angle.cos());
    Some(Shift {
        turn: shift.turn + Vec3::Z * angle,
        ..shift
    })
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;
    use crate::{Tool, clawed_arm};
    use flesh_kernel::Follow;

    const REACH: f32 = 0.014;

    /// A creature with an arm out of its side and a plate on its back.
    const BACK: &str = "creature back {
    anatomy {
        bone trunk {
            points = [(0, 0, 0), (0, 0.6, 0)]
            radius = 0.13
        }
        bone arm {
            parent = trunk.points[0.8]
            points = [(0.1, 0, 0), (0.45, 0, 0)]
            radius = 0.05
        }
    }
}";

    fn open(name: &str) -> (Studio, OrbitCamera, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        // An older run can have had the same number, and left its scars and pose here.
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("back.flesh");
        std::fs::write(&path, BACK).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        draw(&mut studio, &camera, Vec3::new(0.03, 0.42, 0.13));
        (studio, camera, path)
    }

    /// Draws an oval plate around a point.
    fn draw(studio: &mut Studio, camera: &OrbitCamera, at: Vec3) {
        let at = |i: usize| {
            let (sin, cos) = (i as f32 * 0.063).sin_cos();
            camera.locate(at + Vec3::new(0.03 * cos, 0.045 * sin, 0.0))
        };
        assert!(studio.plate_draw(camera, at(0)));
        (1..100).for_each(|i| studio.plate_drag(camera, at(i)));
        studio.plate_release();
    }

    fn drag(studio: &mut Studio, camera: &OrbitCamera, from: [f32; 2], to: [f32; 2]) -> Tied {
        let end = studio.end_near(camera, from, REACH);
        let is_there = studio.bead_near(camera, from, REACH).is_some()
            || matches!(&end, Some(End::Plate(plate)) if studio.can_teach(plate));
        assert!(match is_there {
            true => studio.string_press(camera, from, REACH),
            false => studio.string_pull(camera, from, REACH),
        });
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let at = [0, 1].map(|k| from[k] + (to[k] - from[k]) * t);
            studio.string_drag(camera, at);
        }
        studio.string_release(camera, to, REACH)
    }

    fn joint(studio: &Studio, name: &str, camera: &OrbitCamera) -> [f32; 2] {
        let handle = studio.handle_named(name).unwrap();
        camera.locate(studio.handles()[handle].position)
    }

    fn plate(studio: &Studio, name: &str, camera: &OrbitCamera) -> [f32; 2] {
        camera.locate(studio.flesh().plate(name).unwrap().origin)
    }

    fn raise(studio: &mut Studio, camera: &OrbitCamera) {
        let handle = studio.handle_named("arm.1").unwrap();
        let from = studio.handles()[handle].position;
        let [x, y] = camera.locate(from);
        studio.grab(handle, camera, camera.ray(x, y), Tool::Pose);
        studio.pull(camera.eye(), camera.ray(x - 0.12, y + 0.25), Follow::Limb);
        studio.drop_joint();
    }

    #[test]
    fn a_blade_is_strung_taught_and_saved() {
        let (mut studio, camera, path) = open("strung");
        let blade = plate(&studio, "plate1", &camera);
        let hand = joint(&studio, "arm.1", &camera);
        assert_eq!(drag(&mut studio, &camera, hand, blade), Tied::Fine);
        assert_eq!(studio.armature.ties().len(), 1);
        assert_eq!(drag(&mut studio, &camera, blade, hand), Tied::Tangled);
        assert_eq!(studio.string_dials().len(), 1, "nothing moves yet");
        raise(&mut studio, &camera);
        let glided = plate(&studio, "plate1", &camera);
        assert!((glided[0] - blade[0]).hypot(glided[1] - blade[1]) > 0.01);

        // Drag it by the middle to where it belongs, and turn it by its rim.
        let wanted = [glided[0] - 0.03, glided[1] - 0.02];
        assert_eq!(drag(&mut studio, &camera, glided, wanted), Tied::Fine);
        let now = plate(&studio, "plate1", &camera);
        let miss = (now[0] - wanted[0]).hypot(now[1] - wanted[1]);
        assert!(miss < 4e-3, "missed by {miss}");
        let turn = |studio: &Studio| studio.flesh().plate("plate1").unwrap().turn;
        let before = turn(&studio);
        let posed = studio.flesh().plate("plate1").unwrap();
        let rim = posed.outside(Vec3::Y * 0.85 * posed.radius);
        let rim = camera.locate(rim);
        drag(&mut studio, &camera, rim, [rim[0] + 0.03, rim[1]]);
        assert!(turn(&studio).angle_between(before) > 0.2);
        assert_eq!(studio.string_dials().len(), 3);
        studio.set_string_dial(0, -1.5);
        studio.finish_string_dial();
        assert!((studio.string_dials()[0].value + 1.5).abs() < 1e-2);

        let same = |a: &Studio, b: &Studio| {
            let [a, b] = [a, b].map(|s| s.flesh().plate("plate1").unwrap().clone());
            assert!(a.origin.distance(b.origin) < 1e-3);
            assert!(a.turn.angle_between(b.turn) < 1e-2);
        };
        studio.save().unwrap();
        same(
            &studio,
            &Studio::open(Document::open(&path).unwrap()).unwrap(),
        );
        for _ in 0..3 {
            studio.undo();
        }
        let back = plate(&studio, "plate1", &camera);
        assert!((back[0] - glided[0]).hypot(back[1] - glided[1]) < 1e-3);
        assert!(studio.string_delete("string1"));
        assert!(studio.armature.ties().is_empty());
        studio.save().unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("string1"));
        studio.undo();
        assert_eq!(studio.armature.ties().len(), 1);
    }

    #[test]
    fn the_bead_goes_past_the_middle_to_the_opposite() {
        let (mut studio, camera, _) = open("bead");
        let hand = joint(&studio, "arm.1", &camera);
        let blade = plate(&studio, "plate1", &camera);
        drag(&mut studio, &camera, blade, hand);
        let bead = |studio: &Studio| camera.locate(studio.strings(&camera)[0].bead.unwrap());
        assert!(studio.is_on_bead(&camera, bead(&studio), REACH));
        let from = bead(&studio);
        let to = [from[0] - 0.12, from[1]];
        drag(&mut studio, &camera, from, to);
        assert!(studio.armature.ties()[0].pull < -0.1);
        assert!(
            (bead(&studio)[0] - to[0]).abs() < 0.01,
            "it follows the pointer"
        );
        studio.undo();
        assert_eq!(studio.armature.ties()[0].pull, NEW_PULL);
        let near = studio.string_near(&camera, bead(&studio), 0.005).unwrap();
        assert_eq!(near.name.as_deref(), Some("string1"));
    }

    #[test]
    fn a_drag_from_a_heart_across_ribs_makes_them_breathe() {
        let (mut studio, camera, path) = open("breathing");
        for y in [0.28, 0.14] {
            draw(&mut studio, &camera, Vec3::new(0.0, y, 0.13));
        }
        let spare = studio.beats();
        assert!(spare.len() == 1 && spare[0].is_spare);
        let heart = spare[0].at;
        assert_eq!(drag(&mut studio, &camera, heart, heart), Tied::Unheard);
        assert!(!studio.has_beats());
        let last = plate(&studio, "plate3", &camera);
        assert_eq!(drag(&mut studio, &camera, heart, last), Tied::Held);
        let tie = studio.armature.ties()[0].clone();
        let caught: Vec<&str> = tie.to.iter().map(|to| &**to).collect();
        assert_eq!(caught, ["plate1", "plate2", "plate3"]);
        let beats = studio.beats();
        assert!(beats.len() == 2 && beats[0].is_held && beats[1].is_spare);

        // It is full now, so it can be shown right away.
        let from = plate(&studio, "plate2", &camera);
        let to = [from[0] + 0.02, from[1] + 0.03];
        assert_eq!(drag(&mut studio, &camera, from, to), Tied::Fine);
        assert!(studio.armature.ties()[0].lesson.is_some());
        let at = |studio: &Studio| -> Vec<Vec3> {
            let plates = studio.flesh().plates().iter();
            plates.map(|plate| plate.origin).collect()
        };
        let full = at(&studio);
        assert_eq!(
            drag(&mut studio, &camera, beats[0].at, beats[0].at),
            Tied::Fine
        );
        let rest = at(&studio);
        assert!(rest.iter().zip(&full).all(|(a, b)| a.distance(*b) > 0.02));

        let labels: Vec<String> = studio.string_dials().into_iter().map(|d| d.label).collect();
        assert_eq!(labels, ["Ripple", "Slower", "Nerves"]);
        studio.set_string_dial(1, 2.0);
        studio.finish_string_dial();
        // It plays without a pose, one after the other, and leaves no trace.
        assert!(studio.can_play() && !studio.is_posed());
        studio.play(0.0, 0.5);
        let now = at(&studio);
        let moved = |i: usize| now[i].distance(rest[i]);
        assert!(moved(0) > moved(1) && moved(1) > moved(2));
        studio.stop_playing();
        assert_eq!(at(&studio), rest);

        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.beats(), studio.armature.beats());
        assert_eq!(again.armature.ties(), studio.armature.ties());
        assert!(studio.string_delete("string1"));
        assert!(!studio.has_beats(), "nothing listens to it");
        studio.undo();
        assert!(studio.has_beats());
    }

    #[test]
    fn a_bunch_gets_loose_together_and_swings_after_the_arm() {
        let (mut studio, camera, path) = open("loose");
        draw(&mut studio, &camera, Vec3::new(0.0, 0.2, 0.13));
        let last = plate(&studio, "plate2", &camera);
        let heart = studio.beats()[0].at;
        drag(&mut studio, &camera, heart, last);
        let dials = studio.string_dials();
        assert_eq!(dials.last().unwrap().label, FLOPPY);
        studio.set_string_dial(dials.len() - 1, 0.6);
        studio.finish_string_dial();
        studio.rest_beats();
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        let loose = |studio: &Studio| -> Vec<f32> {
            let plates = studio.armature.plates().iter();
            plates.map(|plate| plate.loose).collect()
        };
        assert_eq!(loose(&again), [0.6, 0.6]);

        assert!(!studio.sway(0.02), "nothing has moved");
        let rest = plate(&studio, "plate1", &camera);
        // The trunk turns with everything on it.
        studio.pose.bend(
            flesh_kernel::Armature::ROOT,
            flesh_kernel::Quat::from_rotation_z(0.4),
        );
        studio.repose();
        let home = plate(&studio, "plate1", &camera);
        assert!(studio.sway(0.02));
        let now = plate(&studio, "plate1", &camera);
        let gap = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!(gap(now, home) > 0.01 && gap(now, rest) < gap(home, rest));
        studio.steady();
        assert_eq!(plate(&studio, "plate1", &camera), home);
        studio.undo();
        assert_eq!(loose(&studio), [0.0, 0.0]);
    }

    #[test]
    fn strings_to_nowhere_and_between_joints_leave_nothing() {
        let arm = clawed_arm();
        let mut studio = Studio::new(arm);
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let at = |studio: &Studio, i: usize| camera.locate(studio.handles()[i].position);
        let (a, b) = (at(&studio, 1), at(&studio, 3));
        assert_eq!(drag(&mut studio, &camera, a, b), Tied::NoPlate);
        assert_eq!(drag(&mut studio, &camera, a, [0.49, 0.49]), Tied::Fine);
        assert!(!studio.string_press(&camera, [0.49, 0.49], REACH));
        assert!(studio.changes.is_empty() && studio.strings(&camera).is_empty());
        let belly = |h: &crate::Handle| studio.armature.is_belly(h.joint);
        let belly = studio.handles().iter().position(belly).unwrap();
        let end = studio.end_near(&camera, at(&studio, belly), REACH).unwrap();
        let joint = studio.armature.find(end.name()).unwrap();
        assert!(!studio.armature.is_belly(joint));
    }
}
