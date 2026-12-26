use std::sync::Arc;

use flesh_creature::{Document, SaveError};
use flesh_kernel::{PosedPlate, Shift, Tie, Vec3};

use super::{Body, Change, Studio};
use crate::{Dial, OrbitCamera};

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

/// A string as it hangs in the current pose.
#[derive(Clone, Debug, PartialEq)]
pub struct HungString {
    /// `None` for one that is still being pulled from somewhere.
    pub name: Option<Arc<str>>,
    /// Along the string, starting at the plate that it moves.
    pub points: Vec<Vec3>,
    pub bead: Option<Vec3>,
    pub pull: f32,
}

/// What became of a string that was let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tied {
    /// All is well, or nothing was asked for.
    Fine,
    /// Two joints. Only plates can be pulled.
    NoPlate,
    /// The two are tied already, or would pull each other in circles.
    Tangled,
}

/// What a string can be tied to.
#[derive(Clone, Debug, PartialEq)]
enum End {
    Plate(Arc<str>),
    Joint(Arc<str>),
}

impl End {
    fn name(&self) -> &Arc<str> {
        let (Self::Plate(name) | Self::Joint(name)) = self;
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
    Pull { from: End, start: Vec3, to: Vec3 },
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
    /// A dial changes what a string knows.
    Tune,
}

impl Studio {
    /// Uses the string tool on what is here, in this order: slides the bead of a string,
    /// shows a plate where it belongs in this pose, or pulls a new string from a plate
    /// or a joint. `reach` is how close to a joint or bead counts as on it, in window
    /// heights. Returns false off the body.
    pub fn string_press(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.picked = None;
        let work = if let Some(tie) = self.bead_near(camera, at, reach) {
            self.picked = Some(tie.to.clone());
            self.slide_bead(camera, at, tie)
        } else {
            let Some(end) = self.end_near(camera, at, reach) else {
                return false;
            };
            if let End::Plate(plate) = &end {
                self.picked = Some(plate.clone());
            }
            match self.start_lesson(camera, at, &end) {
                Some(work) => work,
                None => {
                    let Some(start) = self.end_place(&end) else {
                        return false;
                    };
                    Work::Pull {
                        from: end,
                        start,
                        to: start,
                    }
                }
            }
        };
        self.string_grab = Some(StringGrab {
            before: self.body(),
            work,
        });
        true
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
        let plate = self.flesh.plate(name)?;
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
        let Some(mut grab) = self.string_grab.take() else {
            return;
        };
        match &mut grab.work {
            Work::Pull { start, to: end, .. } => {
                let [_, _, forward] = camera.axes();
                if let Some(at) = on_plane(camera, to, *start, forward) {
                    *end = at;
                }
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
                    self.teach(tie, wanted);
                }
                *at = to;
            }
            Work::Tune => {}
        }
        self.string_grab = Some(grab);
    }

    /// Lets go. A new string is tied to what is here. Saves the creature if it has a
    /// file. The change stands even if that fails.
    pub fn string_release(
        &mut self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Result<Tied, SaveError> {
        let Some(grab) = self.string_grab.take() else {
            return Ok(Tied::Fine);
        };
        if let Work::Pull { from, .. } = &grab.work {
            let end = self.end_near(camera, at, reach);
            let Some(end) = end.filter(|end| end != from) else {
                return Ok(Tied::Fine);
            };
            // A plate goes with a joint, whichever of them came first. Of two plates,
            // the string is drawn from the one that goes along.
            let (to, from) = match (from, &end) {
                (End::Plate(to), other) | (other, End::Plate(to)) => (to, other.name()),
                (End::Joint(_), End::Joint(_)) => return Ok(Tied::NoPlate),
            };
            let tie = Tie {
                name: "new".into(),
                from: from.clone(),
                to: to.clone(),
                pull: NEW_PULL,
                lesson: None,
            };
            let to = to.clone();
            if !self.add_tie(tie) {
                return Ok(Tied::Tangled);
            }
            self.picked = Some(to);
            self.repose();
        }
        self.finish_strings(grab.before).map(|()| Tied::Fine)
    }

    /// Makes what was done to the strings one step to undo, and saves it.
    fn finish_strings(&mut self, before: Body) -> Result<(), SaveError> {
        if self.armature.ties() == before.armature.ties() {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            return Ok(());
        }
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
        self.document.as_mut().map_or(Ok(()), Document::release)
    }

    /// Cuts a string. Returns false if there is none by that name, or if the
    /// creature's file inherits it.
    pub fn string_delete(&mut self, name: &str) -> Result<bool, SaveError> {
        let before = self.body();
        if let Some(document) = &mut self.document
            && !document.delete_tie(name)
        {
            document.cancel();
            return Ok(false);
        }
        if !self.armature.remove_tie(name) {
            return Ok(false);
        }
        self.repose();
        self.finish_strings(before).map(|()| true)
    }

    /// All strings, and the one that is being pulled.
    pub fn strings(&self, camera: &OrbitCamera) -> Vec<HungString> {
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
                    pull: tie.pull,
                }
            })
            .filter(|string| !string.points.is_empty())
            .collect();
        if let Some(StringGrab {
            work: Work::Pull { start, to, .. },
            ..
        }) = &self.string_grab
        {
            hung.push(HungString {
                name: None,
                points: sag(*start, *to, camera),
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
            let points: Vec<_> = string.points.iter().map(|p| camera.locate(*p)).collect();
            let gaps = points.windows(2).map(|ends| gap(at, ends[0], ends[1]));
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
        self.handle_near(camera, at, reach)
            .map(joint)
            .or_else(|| self.plate_near(camera, at).map(End::Plate))
            .or_else(|| self.handle_under(camera.eye(), ray, false).map(joint))
    }

    fn end_place(&self, end: &End) -> Option<Vec3> {
        match end {
            End::Plate(name) => self.flesh.plate(name).map(|plate| plate.origin),
            End::Joint(name) => {
                let joint = self.armature.find(name)?;
                let joints = self.armature.joints(&self.pose);
                let found = joints.into_iter().find(|(other, _)| *other == joint);
                found.map(|(_, at)| at)
            }
        }
    }

    /// The way a string hangs from its plate to what it listens to. Empty if either is
    /// gone.
    fn hang(&self, tie: &Tie, camera: &OrbitCamera) -> Vec<Vec3> {
        let from = End::Plate(tie.from.clone());
        let from = self.end_place(&from).or_else(|| {
            let joint = End::Joint(tie.from.clone());
            self.end_place(&joint)
        });
        let to = self.flesh.plate(&tie.to).map(|plate| plate.origin);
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

    /// What can be tuned about how the picked plate moves in this pose.
    pub fn string_dials(&self) -> Vec<Dial> {
        let dial = |(_, shift): (_, Shift)| Dial {
            label: "Sink or rise here".to_owned(),
            value: shift.rise,
            range: [-RISE, RISE],
        };
        self.pupil().map(dial).into_iter().collect()
    }

    /// Turns the dial. Finish with
    /// [`finish_string_dial`](Self::finish_string_dial).
    pub fn set_string_dial(&mut self, value: f32) {
        let Some((tie, shift)) = self.pupil() else {
            return;
        };
        if self.string_grab.is_none() {
            self.string_grab = Some(StringGrab {
                before: self.body(),
                work: Work::Tune,
            });
        }
        let rise = value.clamp(-RISE, RISE);
        self.teach(&tie, Shift { rise, ..shift });
    }

    pub fn finish_string_dial(&mut self) -> Result<(), SaveError> {
        match self.string_grab.take() {
            Some(grab) => self.finish_strings(grab.before),
            None => Ok(()),
        }
    }

    /// Whether dragging this plate shows it where it belongs in this pose.
    pub fn can_teach(&self, plate: &str) -> bool {
        matches!(self.armature.pupil(&self.pose, plate), Ok(Some(_)))
    }

    fn teach(&mut self, tie: &str, wanted: Shift) {
        let mut taught = self.armature.clone();
        if let Ok(true) = taught.teach(&self.pose, tie, wanted)
            && let Some(tie) = taught.tie_mut(tie)
        {
            self.set_tie(tie);
        }
    }

    /// Brings the body up to date with a changed string.
    fn set_tie(&mut self, tie: &Tie) {
        if let Some(document) = &mut self.document {
            if !document.set_tie(tie) {
                return;
            }
            let Some(armature) = document.build().armature else {
                return;
            };
            self.armature = armature;
        } else if let Some(old) = self.armature.tie_mut(&tie.name) {
            *old = tie.clone();
        }
        self.repose();
    }

    /// Ties a new string under a name of its own.
    fn add_tie(&mut self, mut tie: Tie) -> bool {
        if let Some(document) = &mut self.document {
            let armature = document
                .add_tie(&tie)
                .and_then(|_| document.build().armature);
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
        self.armature.add_tie(tie)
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
        assert!(studio.plate_press(camera, at(0)));
        (1..100).for_each(|i| studio.plate_drag(camera, at(i)));
        studio.plate_release().unwrap();
    }

    fn drag(studio: &mut Studio, camera: &OrbitCamera, from: [f32; 2], to: [f32; 2]) -> Tied {
        assert!(studio.string_press(camera, from, REACH));
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let at = [0, 1].map(|k| from[k] + (to[k] - from[k]) * t);
            studio.string_drag(camera, at);
        }
        studio.string_release(camera, to, REACH).unwrap()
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
        studio.drop_joint().unwrap();
    }

    #[test]
    fn a_blade_is_strung_taught_and_saved() {
        let (mut studio, camera, path) = open("strung");
        let blade = plate(&studio, "plate1", &camera);
        let hand = joint(&studio, "arm.1", &camera);
        assert_eq!(drag(&mut studio, &camera, hand, blade), Tied::Fine);
        assert_eq!(studio.armature.ties().len(), 1);
        assert_eq!(drag(&mut studio, &camera, blade, hand), Tied::Tangled);
        assert!(studio.string_dials().is_empty(), "nothing moves yet");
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
        assert_eq!(studio.string_dials().len(), 1);
        studio.set_string_dial(-1.5);
        studio.finish_string_dial().unwrap();
        assert!((studio.string_dials()[0].value + 1.5).abs() < 1e-2);

        let same = |a: &Studio, b: &Studio| {
            let [a, b] = [a, b].map(|s| s.flesh().plate("plate1").unwrap().clone());
            assert!(a.origin.distance(b.origin) < 1e-3);
            assert!(a.turn.angle_between(b.turn) < 1e-2);
        };
        same(
            &studio,
            &Studio::open(Document::open(&path).unwrap()).unwrap(),
        );
        for _ in 0..3 {
            studio.undo().unwrap();
        }
        let back = plate(&studio, "plate1", &camera);
        assert!((back[0] - glided[0]).hypot(back[1] - glided[1]) < 1e-3);
        assert!(studio.string_delete("string1").unwrap());
        assert!(studio.armature.ties().is_empty());
        assert!(!std::fs::read_to_string(&path).unwrap().contains("string1"));
        studio.undo().unwrap();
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
        studio.undo().unwrap();
        assert_eq!(studio.armature.ties()[0].pull, NEW_PULL);
        let near = studio.string_near(&camera, bead(&studio), 0.005).unwrap();
        assert_eq!(near.name.as_deref(), Some("string1"));
    }

    #[test]
    fn strings_to_nowhere_and_between_joints_leave_nothing() {
        let (arm, joints) = clawed_arm();
        let mut studio = Studio::new(arm, joints);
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
