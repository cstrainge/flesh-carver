use std::sync::Arc;

use flesh_creature::Called;
use flesh_kernel::{Bulge, Field, Strap, Vec3};

use super::{
    Body, Change, Studio,
    muscle_groups::{count_dial, step_dials, tuned},
};
use crate::{Dial, OrbitCamera};

/// How far from the middle of a selected muscle the skin still counts as its flesh, relative
/// to how thick it is.
const WITHIN: f32 = 1.4;
/// How far apart dots are at least for another between them, compared with the reach.
const ROOM: f32 = 2.5;
/// The same along the muscle, as a part of it.
const CLOSEST: f32 = 0.37;
/// The dials from here on are about all muscles of a group together.
pub(super) const COUNT: usize = 8;
/// Bulges that are dragged this close to another, along the muscle, melt into it.
const MELTS: f32 = 0.05;
/// How far a hand moves before it counts, in window heights. Less is a click.
const SHAKE: f32 = 0.004;
/// As thick as the slider makes a muscle, relative to its length.
const THICKEST: f32 = 0.25;
/// As thin as a hand can pinch it, relative to its ends.
const PINCH: f32 = 0.5;

/// A place on a strung muscle that can be grabbed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knot {
    pub at: Vec3,
    /// Whether it holds an end, and not a bulge.
    pub is_end: bool,
    /// Whether there is no bulge yet, but a drag from here makes one.
    pub is_spare: bool,
}

/// What became of a muscle that was let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strung {
    Fine,
    /// It went nowhere.
    TooShort,
}

/// A strung muscle in the hand.
pub(super) struct StrapGrab {
    before: Body,
    work: Work,
}

enum Work {
    /// A new one, from here to the pointer.
    Draw {
        from: Vec3,
        /// The body without it.
        flesh: Field,
    },
    End {
        end: usize,
        strap: Strap,
        /// The body without it.
        flesh: Field,
    },
    Belly {
        /// As it was at first. Each move starts over from here.
        strap: Strap,
        /// How far along it the hand is.
        at: f32,
        hold: Hold,
        moved: bool,
    },
    /// One of its bulges, to steer it around things.
    Path {
        strap: Strap,
        bulge: usize,
        /// The body without it.
        flesh: Field,
    },
    /// A slider changes it.
    Tune,
}

/// How a hand on a belly moves it.
struct Hold {
    /// Where it was put down, and the same in the image.
    from: Vec3,
    pointer: [f32; 2],
    facing: Vec3,
    /// Moving this far this way goes from one end of the muscle to the other.
    along: Vec3,
    /// This way is thicker.
    out: Vec3,
}

/// The name of a muscle that is not in the creature yet. No part can have one like it.
const NEW: &str = "a new muscle";
/// And for the other side of the body.
const NEW_TWIN: &str = "its twin";

impl Studio {
    /// Takes hold of a strung muscle here, by an end or by its flesh. With `on_joint` it
    /// starts to string a new one instead, unless an end is closer. `reach` is how close
    /// to an end counts as on it, in window heights. Returns false if there is neither.
    pub fn strap_press(
        &mut self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
        on_joint: bool,
    ) -> bool {
        let work = self
            .grab_end(camera, at, reach, on_joint)
            .or_else(|| self.grab_path(camera, at, reach))
            .or_else(|| self.grab_belly(camera, at, on_joint))
            .or_else(|| {
                let from = self
                    .flesh
                    .raycast(camera.eye(), camera.ray(at[0], at[1]))
                    .filter(|_| on_joint)?;
                self.picked_strap = None;
                let flesh = self.flesh.clone();
                Some(Work::Draw { from, flesh })
            });
        let Some(work) = work else {
            self.picked_strap = None;
            return false;
        };
        if let Work::End { strap, .. } = &work {
            self.picked_strap = Some(strap.name.clone());
        }
        self.strap_grab = Some(StrapGrab {
            before: self.body(),
            work,
        });
        true
    }

    /// Whether one of the ends of the muscle selected last can be taken hold of here.
    pub fn is_on_strap_end(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.grab_end(camera, at, reach, false).is_some()
    }

    fn grab_end(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
        on_joint: bool,
    ) -> Option<Work> {
        let picked = self.strap_end_near(self.picked_strap(), camera, at, reach);
        let (strap, end, near) = picked.or_else(|| {
            // One that is not selected only counts where its own flesh is under the pointer.
            let hit = self
                .flesh
                .raycast(camera.eye(), camera.ray(at[0], at[1]))
                .filter(|_| !on_joint)?;
            let (name, _) = self.flesh.strap_at(hit)?;
            self.strap_end_near(self.strap_named(name), camera, at, reach)
        })?;
        let joint = self
            .handle_near(camera, at, reach)
            .filter(|_| on_joint)
            .map_or(f32::INFINITY, |joint| {
                let [x, y] = camera.locate(self.handles[joint].position);
                (x - at[0]).hypot(y - at[1])
            });
        if joint < near {
            return None;
        }
        let mut bare = self.armature.clone();
        bare.remove_strap(&strap.name);
        Some(Work::End {
            end,
            strap: strap.clone(),
            flesh: bare.compile_posed(&self.pose).ok()?,
        })
    }

    /// The end of a muscle that is close enough to a place in the image, and how close.
    fn strap_end_near<'a>(
        &self,
        strap: Option<&'a Strap>,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<(&'a Strap, usize, f32)> {
        let strap = strap?;
        let line = self.flesh.strap_line(&strap.name);
        let away = |p: Vec3| {
            let [x, y] = camera.locate(p);
            (x - at[0]).hypot(y - at[1])
        };
        let ends = [line.first()?.1, line.last()?.1].map(away);
        let end = usize::from(ends[1] < ends[0]);
        (ends[end] <= reach).then_some((strap, end, ends[end]))
    }

    /// Whether [`strap_press`](Self::strap_press) would take hold of a muscle here, and
    /// not string a new one.
    pub fn is_on_strap(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
        on_joint: bool,
    ) -> bool {
        let under = || self.strap_under(camera.eye(), camera.ray(at[0], at[1]));
        self.grab_end(camera, at, reach, on_joint).is_some()
            || under().is_some_and(|name| !on_joint || self.picked_strap.as_ref() == Some(&name))
    }

    pub fn picked_strap_name(&self) -> Option<Arc<str>> {
        self.picked_strap().map(|strap| strap.name.clone())
    }

    /// Whether an end of the selected muscle is here.
    pub fn is_on_picked_end(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.strap_end_near(self.picked_strap(), camera, at, reach)
            .is_some()
    }

    pub fn has_picked_strap(&self) -> bool {
        self.picked_strap().is_some()
    }

    /// Selects the strung muscle under a ray. Returns false if there is none.
    pub fn pick_strap_under(&mut self, origin: Vec3, ray: Vec3) -> bool {
        self.picked_strap = self.strap_under(origin, ray);
        self.picked_strap.is_some()
    }

    /// The bulge of the selected muscle whose dot is here.
    fn path_dot(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<usize> {
        if self.muscles().len() > 1 {
            return None;
        }
        let strap = self.picked_strap()?;
        let line = self.flesh.strap_line(&strap.name);
        let away = |bulge: &Bulge| {
            let (_, place) = line.iter().find(|(at, _)| (at - bulge.at).abs() < 1e-3)?;
            let [x, y] = camera.locate(*place);
            Some((x - at[0]).hypot(y - at[1])).filter(|away| *away < reach)
        };
        let dots = strap.bulges.iter().enumerate();
        let dots = dots.filter_map(|(i, bulge)| Some((i, away(bulge)?)));
        dots.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    /// Whether a dot in the middle of the selected muscle is here.
    pub fn is_on_path_dot(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.path_dot(camera, at, reach).is_some() || self.spare_dot(camera, at, reach).is_some()
    }

    /// Whether a dot of a muscle that is selected alone is here.
    pub fn is_on_dot(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.muscles().len() == 1
            && (self.is_on_picked_end(camera, at, reach) || self.is_on_path_dot(camera, at, reach))
    }

    /// The muscle that is not selected but shows its dots, because the pointer is on it or
    /// on one of them.
    pub fn hinted_muscle(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<Arc<str>> {
        let hit = self.seen().raycast(camera.eye(), camera.ray(at[0], at[1]));
        let away = |p: Vec3| {
            let [x, y] = camera.locate(p);
            (x - at[0]).hypot(y - at[1])
        };
        let is_free = |name: &str| self.muscles().iter().all(|muscle| **muscle != *name);
        // What is behind the body, or beside it, is not what the hand is after.
        let is_in_front = |strap: &Strap, p: Vec3| {
            let off = 4.0 * size(strap);
            let far = camera.eye().distance(p);
            hit.is_none_or(|hit| camera.eye().distance(hit) > far - off)
        };
        let straps = self.armature.straps().iter();
        let near = straps
            .filter(|strap| is_free(&strap.name))
            .filter_map(|strap| {
                let dots = self.dots_of(&strap.name);
                let near = dots.into_iter().filter(|dot| is_in_front(strap, *dot));
                let near = near.map(away).fold(f32::INFINITY, f32::min);
                (near < reach).then_some((strap, near))
            });
        let near = near.min_by(|a, b| a.1.total_cmp(&b.1));
        near.map(|(strap, _)| strap.name.clone()).or_else(|| {
            let (name, _) = self.flesh.strap_at(hit?)?;
            is_free(name).then(|| name.into())
        })
    }

    /// Where a muscle can be taken hold of, or all of its group if it has one.
    pub fn dots_of(&self, name: &str) -> Vec<Vec3> {
        let mates = self.mates(name);
        if mates.len() > 1 {
            let straps = mates.iter().filter_map(|name| self.strap_named(name));
            return self.ends_of(&straps.cloned().collect::<Vec<_>>()).into();
        }
        self.knots_of(name)
            .into_iter()
            .map(|knot| knot.at)
            .collect()
    }

    /// Whether one of a muscle's dots is here.
    pub fn is_near_dot(
        &self,
        dots: &[Vec3],
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> bool {
        dots.iter().any(|dot| {
            let [x, y] = camera.locate(*dot);
            (x - at[0]).hypot(y - at[1]) < reach
        })
    }

    /// Selects a muscle, or its group, if one of its dots is here to be dragged.
    pub fn pick_by_dot(&mut self, name: &str, camera: &OrbitCamera, at: [f32; 2], reach: f32) {
        if self.is_near_dot(&self.dots_of(name), camera, at, reach) {
            self.pick_muscles(name);
        }
    }

    /// Where along the muscle that is selected alone a point of the skin is, if it is on it.
    /// A soft one lies so deep that most of what shows is the limb.
    fn along_picked(&self, hit: Vec3) -> Option<f32> {
        let strap = self.picked_strap().filter(|_| self.muscles().len() == 1)?;
        let wide = (1.0 + 2.0 * strap.flat).sqrt();
        let line = self.flesh.strap_line(&strap.name);
        let near = line.windows(2).map(|ends| {
            let [(from, a), (to, b)] = [ends[0], ends[1]];
            let way = b - a;
            let t = (hit - a).dot(way) / way.length_squared().max(1e-12);
            let t = t.clamp(0.0, 1.0);
            (from + (to - from) * t, hit.distance(a + way * t))
        });
        let (at, far) = near.min_by(|a, b| a.1.total_cmp(&b.1))?;
        (far < WITHIN * wide * strap.profile(at)).then_some(at)
    }

    /// Whether the skin here belongs to a selected muscle.
    pub fn is_on_picked_flesh(&self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let hit = self.seen().raycast(camera.eye(), camera.ray(at[0], at[1]));
        hit.is_some_and(|hit| {
            let on = self.flesh.strap_at(hit);
            on.is_some_and(|(name, _)| self.muscles().iter().any(|muscle| **muscle == *name))
                || self.along_picked(hit).is_some()
        })
    }

    /// Places on the muscle that is selected alone where a drag makes another bulge. There
    /// are none where they would be in the way of its dots.
    fn spare_bulges(&self, camera: &OrbitCamera, reach: f32) -> Vec<(f32, Vec3)> {
        let Some(strap) = self.picked_strap().filter(|_| self.muscles().len() == 1) else {
            return Vec::new();
        };
        let line = self.flesh.strap_line(&strap.name);
        let place = |at: f32| {
            let ends = line.windows(2).find(|ends| ends[1].0 >= at)?;
            let [(a, from), (b, to)] = [ends[0], ends[1]];
            Some(from.lerp(to, ((at - a) / (b - a).max(1e-6)).clamp(0.0, 1.0)))
        };
        let mut knots = vec![0.0];
        knots.extend(strap.bulges.iter().map(|bulge| bulge.at));
        knots.push(1.0);
        let spare = knots.windows(2).filter_map(|ends| {
            let at = 0.5 * (ends[0] + ends[1]);
            let there = place(at)?;
            let [x, y] = camera.locate(there);
            let has_room = [ends[0], ends[1]].into_iter().all(|knot| {
                place(knot).is_some_and(|knot| {
                    let [a, b] = camera.locate(knot);
                    (x - a).hypot(y - b) > ROOM * reach
                })
            });
            (has_room && ends[1] - ends[0] > CLOSEST).then_some((at, there))
        });
        spare.collect()
    }

    /// The same places, to show them.
    pub fn spare_knots(&self, camera: &OrbitCamera, reach: f32) -> Vec<Knot> {
        if self.strap_grab.is_some() {
            return Vec::new();
        }
        let spare = self.spare_bulges(camera, reach).into_iter();
        let knots = spare.map(|(_, at)| Knot {
            at,
            is_end: false,
            is_spare: true,
        });
        knots.collect()
    }

    fn spare_dot(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<f32> {
        let away = |place: Vec3| {
            let [x, y] = camera.locate(place);
            (x - at[0]).hypot(y - at[1])
        };
        let spare = self.spare_bulges(camera, reach).into_iter();
        let near = spare.map(|(along, place)| (along, away(place)));
        let near = near.min_by(|a, b| a.1.total_cmp(&b.1))?;
        (near.1 < reach).then_some(near.0)
    }

    fn grab_path(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<Work> {
        let mut strap = self.picked_strap()?.clone();
        let bulge = match self.path_dot(camera, at, reach) {
            Some(bulge) => bulge,
            None => strap.bulge_at(self.spare_dot(camera, at, reach)?),
        };
        let mut bare = self.armature.clone();
        bare.remove_strap(&strap.name);
        let flesh = bare.compile_posed(&self.pose).ok()?;
        Some(Work::Path {
            strap,
            bulge,
            flesh,
        })
    }

    fn grab_belly(&mut self, camera: &OrbitCamera, at: [f32; 2], on_joint: bool) -> Option<Work> {
        let ray = camera.ray(at[0], at[1]);
        let hit = self.seen().raycast(camera.eye(), ray)?;
        let picked = || {
            let along = self.along_picked(hit)?;
            Some((self.picked_strap.as_deref()?, along))
        };
        let (name, along) = self.flesh.strap_at(hit).or_else(picked)?;
        // From a joint a new one starts, unless this is what is being worked on.
        if on_joint && self.picked_strap.as_deref() != Some(name) {
            return None;
        }
        let strap = self.strap_named(name)?.clone();
        let hold = Hold::new(&self.flesh, name, along, hit, at, camera)?;
        self.picked_strap = Some(strap.name.clone());
        Some(Work::Belly {
            strap,
            at: along,
            hold,
            moved: false,
        })
    }

    /// Brings what is in hand to the pointer.
    pub fn strap_drag(&mut self, camera: &OrbitCamera, to: [f32; 2]) {
        let Some(mut grab) = self.strap_grab.take() else {
            return;
        };
        let on = |flesh: &Field| flesh.raycast(camera.eye(), camera.ray(to[0], to[1]));
        match &mut grab.work {
            Work::Draw { from, flesh } => {
                // Off the body there is nothing to hold on to.
                let strap = on(flesh).and_then(|to| Strap::between(NEW, flesh, [*from, to]));
                self.armature.remove_strap(NEW);
                self.armature.remove_strap(NEW_TWIN);
                if let Some(strap) = strap {
                    if let Some(mut twin) = self.twin_strap(&strap) {
                        twin.name = NEW_TWIN.into();
                        self.armature.add_strap(twin);
                    }
                    self.armature.add_strap(strap);
                }
                self.repose();
            }
            Work::End { end, strap, flesh } => {
                if let Some(to) = on(flesh)
                    && strap.move_end(*end, flesh, to)
                {
                    self.show_strap(strap);
                }
            }
            Work::Path {
                strap,
                bulge,
                flesh,
            } => {
                if let Some(to) = on(flesh) {
                    let mut steered = strap.clone();
                    if steered.steer(*bulge, flesh, flesh.at_rest(to)) {
                        if melts(strap, *bulge, along(strap, flesh, to)) {
                            steered.bulges.remove(*bulge);
                        }
                        self.show_strap(&steered);
                    }
                }
            }
            Work::Belly {
                strap,
                at,
                hold,
                moved,
            } => {
                let [x, y] = hold.pointer;
                *moved |= (to[0] - x).hypot(to[1] - y) > SHAKE;
                if *moved && let Some([along, out]) = hold.moved(camera, to) {
                    let strap = kneaded(strap, *at, along, out);
                    self.show_strap(&strap);
                }
            }
            Work::Tune => {}
        }
        self.strap_grab = Some(grab);
    }

    /// Lets go of a muscle.
    pub fn strap_release(&mut self) -> Strung {
        let Some(grab) = self.strap_grab.take() else {
            return Strung::Fine;
        };
        let is_new = matches!(grab.work, Work::Draw { .. });
        if self.armature.straps() == grab.before.armature.straps() {
            return if is_new {
                Strung::TooShort
            } else {
                Strung::Fine
            };
        }
        let kept = if is_new {
            self.keep_new_strap()
        } else {
            self.keep_strap()
        };
        if kept.is_none() {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            self.set_body(grab.before);
            self.repose();
            return Strung::Fine;
        }
        self.picked_strap = kept;
        self.repose();
        self.changes
            .push((self.strokes.len(), Change::Shape(grab.before)));
        self.undone.clear();
        if let Some(document) = &mut self.document {
            document.release();
        }
        Strung::Fine
    }

    /// Gives the muscle that was just strung a name of its own, in the file too.
    fn keep_new_strap(&mut self) -> Option<Arc<str>> {
        let mut strap = self.strap_named(NEW)?.clone();
        let twin = self.strap_named(NEW_TWIN).cloned();
        if let Some(document) = &mut self.document {
            let called = match twin {
                Some(_) => Called::On(strap.side(&self.armature)),
                None => Called::Alone,
            };
            let name = document.add_strap(&strap, called)?;
            if let Some(twin) = twin {
                document.also(|document| document.add_strap(&twin, Called::TwinOf(&name)));
            }
            self.armature = document.build().armature?;
            return Some(name.into());
        }
        self.armature.remove_strap(NEW);
        strap.name = (1..)
            .map(|i| format!("muscle{i}"))
            .find(|name| self.strap_named(name).is_none())?
            .into();
        let name = strap.name.clone();
        self.armature.add_strap(strap);
        Some(name)
    }

    /// Puts the shape of the muscle in hand in the file.
    fn keep_strap(&mut self) -> Option<Arc<str>> {
        let strap = self.picked_strap()?.clone();
        let twin = self.other(&strap.name);
        let twin = twin.and_then(|twin| self.strap_named(&twin).cloned());
        if let Some(document) = &mut self.document {
            if !document.set_strap(&strap) {
                return None;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_strap(&twin));
            }
            self.armature = document.build().armature?;
        }
        Some(strap.name)
    }

    /// Takes a strung muscle off the creature. Returns false if there is none by that
    /// name, or if the creature's file inherits it.
    pub fn strap_delete(&mut self, name: &str) -> bool {
        if self.strap_named(name).is_none() {
            return false;
        }
        let before = self.body();
        let twin = self.other(name);
        if let Some(document) = &mut self.document {
            if !document.delete_strap(name) {
                document.cancel();
                return false;
            }
            if let Some(twin) = &twin {
                document.also(|document| document.delete_strap(twin));
            }
            document.release();
        }
        self.armature.remove_strap(name);
        if let Some(twin) = &twin {
            self.armature.remove_strap(twin);
        }
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
        self.repose();
        true
    }

    /// The strung muscle whose flesh a ray hits first.
    pub fn strap_under(&self, origin: Vec3, ray: Vec3) -> Option<Arc<str>> {
        let hit = self.seen().raycast(origin, ray)?;
        self.flesh.strap_at(hit).map(|(name, _)| name.into())
    }

    /// The one that goes along with it on the other side, if the mirror is on.
    pub fn other_strap(&self, name: &str) -> Option<Arc<str>> {
        self.other(name)
    }

    /// A few points along a strung muscle.
    pub fn strap_line(&self, name: &str) -> Vec<Vec3> {
        let line = self.flesh.strap_line(name);
        line.into_iter().map(|(_, at)| at).collect()
    }

    /// The ends and the bulges of the muscle that was in hand last.
    pub fn knots(&self) -> Vec<Knot> {
        if self.muscles().len() > 1 {
            return Vec::new();
        }
        let drawing = self.strap_grab.as_ref();
        let drawing = drawing.is_some_and(|grab| matches!(grab.work, Work::Draw { .. }));
        match (drawing, &self.picked_strap) {
            (true, _) => self.knots_of(NEW),
            (false, Some(name)) => self.knots_of(name),
            (false, None) => Vec::new(),
        }
    }

    fn knots_of(&self, name: &str) -> Vec<Knot> {
        let Some(strap) = self.strap_named(name) else {
            return Vec::new();
        };
        let line = self.flesh.strap_line(&strap.name);
        // Joints that it passes are on the line too, but there is nothing to grab.
        let is_bulge = |at: f32| {
            strap
                .bulges
                .iter()
                .any(|bulge| (bulge.at - at).abs() < 1e-3)
        };
        let knots = line.iter().enumerate().map(|(i, (at, place))| {
            let is_end = i == 0 || i + 1 == line.len();
            (is_end || is_bulge(*at)).then_some(Knot {
                at: *place,
                is_end,
                is_spare: false,
            })
        });
        knots.flatten().collect()
    }

    /// What can be tuned about the muscle that was in hand last.
    pub fn strap_dials(&self) -> Vec<Dial> {
        if self.muscles().len() > 1 {
            return self.group_dials();
        }
        let Some(strap) = self.picked_strap() else {
            return Vec::new();
        };
        let line = self.strap_line(&strap.name);
        let long: f32 = line.windows(2).map(|ends| ends[0].distance(ends[1])).sum();
        let size = size(strap);
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        vec![
            dial("Size", size, [0.001, size.max(THICKEST * long)]),
            dial("Flat", strap.flat, [0.0, 1.0]),
            dial("Tone", strap.tone, [0.0, 1.0]),
            dial("Soft", strap.soft, [0.0, 1.0]),
            dial("Tendon", strap.taut, [0.0, 1.0]),
            dial("Bulge at", thickest_at(strap), [0.0, 1.0]),
        ]
        .into_iter()
        .chain(step_dials(strap))
        .chain(self.is_whole_group().then(|| count_dial(1)))
        .collect()
    }

    /// Turns a dial. Finish with [`finish_strap_dial`](Self::finish_strap_dial).
    pub fn set_strap_dial(&mut self, index: usize, value: f32) {
        // How many there are changes a group, even if it has only one.
        if self.muscles().len() > 1 || index >= COUNT {
            return self.set_group_dial(index, value);
        }
        let Some(mut strap) = self.picked_strap().cloned() else {
            return;
        };
        if self.strap_grab.is_none() {
            self.strap_grab = Some(StrapGrab {
                before: self.body(),
                work: Work::Tune,
            });
        }
        strap = tuned(&strap, index, value.max(0.001) / size(&strap), value);
        self.show_strap(&strap);
    }

    /// Makes what a dial did one step to undo.
    pub fn finish_strap_dial(&mut self) {
        if self.muscles_in_hand() {
            self.muscles_release();
            return;
        }
        self.strap_release();
    }

    pub(super) fn strap_named(&self, name: &str) -> Option<&Strap> {
        let mut straps = self.armature.straps().iter();
        straps.find(|strap| &*strap.name == name)
    }

    /// The one for the other side, if the mirror is on.
    fn twin_strap(&self, strap: &Strap) -> Option<Strap> {
        strap.twin(&self.armature).filter(|_| self.is_mirrored())
    }

    pub(super) fn picked_strap(&self) -> Option<&Strap> {
        self.strap_named(self.picked_strap.as_deref()?)
    }

    /// Shows a changed muscle on the body. It only goes in the file when it is let go.
    fn show_strap(&mut self, strap: &Strap) {
        let twin = self.twin_of_reshaped(strap);
        for strap in twin.iter().chain([strap]) {
            if let Some(old) = self.armature.strap_mut(&strap.name) {
                *old = strap.clone();
            }
        }
        self.repose();
    }
}

impl Studio {
    /// What becomes of the muscle on the other side when one changes into `strap`. It
    /// looks the same, and only an end that moved here moves there.
    pub(super) fn twin_of_reshaped(&self, strap: &Strap) -> Option<Strap> {
        let name = self.other(&strap.name)?;
        let (old, twin) = (self.strap_named(&strap.name)?, self.strap_named(&name)?);
        let mut ends = twin.ends.clone();
        for ((end, old), new) in ends.iter_mut().zip(&old.ends).zip(&strap.ends) {
            if new != old
                && let Some(moved) = new.twin(&self.armature)
            {
                *end = moved;
            }
        }
        Some(Strap {
            name,
            ends,
            group: twin.group.clone(),
            bulges: strap.mirrored_bulges(),
            ..strap.clone()
        })
    }
}

impl Hold {
    fn new(
        flesh: &Field,
        name: &str,
        at: f32,
        from: Vec3,
        pointer: [f32; 2],
        camera: &OrbitCamera,
    ) -> Option<Self> {
        let [_, up, facing] = camera.axes();
        let line = flesh.strap_line(name);
        let next = line.iter().position(|(along, _)| *along > at);
        let next = next.unwrap_or(line.len() - 1).max(1);
        let ((a, from_a), (b, to_b)) = (line[next - 1], line[next]);
        // As the artist sees it. A muscle that points at the camera must not race.
        let run = (to_b - from_a) / (b - a).max(1e-4);
        let seen = run.reject_from(facing);
        let way = seen.try_normalize()?;
        let along = way * seen.length().max(0.4 * run.length());

        let across = facing.cross(way);
        let piece = flesh.strap(name).nth(next - 1)?;
        let [_, _, front] = piece.posed.frame();
        // Away from the bone is thicker. Where it lies right in front of the bone, up is.
        let tilt = front.dot(across);
        let sign = if tilt.abs() > 0.08 {
            tilt
        } else {
            across.dot(up)
        };
        Some(Self {
            from,
            pointer,
            facing,
            along,
            out: across * 1f32.copysign(sign),
        })
    }

    /// How far the hand went along the muscle, from 0 to 1, and out of it, in meters.
    fn moved(&self, camera: &OrbitCamera, to: [f32; 2]) -> Option<[f32; 2]> {
        let (eye, ray) = (camera.eye(), camera.ray(to[0], to[1]));
        let t = (self.from - eye).dot(self.facing) / ray.dot(self.facing);
        let by = eye + ray * t - self.from;
        let along = by.dot(self.along) / self.along.length_squared();
        (t.is_finite() && t > 0.0).then_some([along, by.dot(self.out)])
    }
}

/// How far along a muscle it is thickest.
pub(super) fn thickest_at(strap: &Strap) -> f32 {
    let bulges = strap.bulges.iter();
    let thickest = bulges.max_by(|a, b| a.radius.total_cmp(&b.radius));
    thickest.map_or(0.5, |bulge| bulge.at)
}

/// A muscle that is thickest somewhere else along it.
pub(super) fn bulging_at(strap: &Strap, at: f32) -> Strap {
    let mut strap = strap.clone();
    let index = strap.bulge_at(thickest_at(&strap));
    let bulge = strap.bulges[index];
    strap.set_bulge(index, Bulge { at, ..bulge });
    strap
}

/// How thick a muscle is at its thickest.
pub(super) fn size(strap: &Strap) -> f32 {
    let bulges = strap.bulges.iter().map(|bulge| bulge.radius);
    bulges.fold(strap.thickness, f32::max)
}

/// Whether a bulge that goes to `at` comes so close to the next one that it melts into it.
fn melts(strap: &Strap, index: usize, at: f32) -> bool {
    let before = index.checked_sub(1).map(|i| strap.bulges[i].at);
    let after = strap.bulges.get(index + 1).map(|next| next.at);
    before.is_some_and(|before| at < before + MELTS)
        || after.is_some_and(|after| at > after - MELTS)
}

/// How far from its start to its end a place on the skin of the body is.
fn along(strap: &Strap, flesh: &Field, to: Vec3) -> f32 {
    let [Some(from), Some(end)] = [0, 1].map(|end| strap.ends[end].place(flesh)) else {
        return 0.5;
    };
    let chord = end - from;
    (flesh.at_rest(to) - from).dot(chord) / chord.length_squared().max(1e-8)
}

/// A muscle after a hand at `at` along it moved its flesh.
fn nearest_bulge(strap: &Strap, at: f32) -> Option<usize> {
    let bulges = strap.bulges.iter().map(|bulge| (bulge.at - at).abs());
    let nearest = bulges.enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
    nearest.map(|(index, _)| index)
}

fn kneaded(strap: &Strap, at: f32, along: f32, out: f32) -> Strap {
    let mut strap = strap.clone();
    // The bulge that is there comes along, wherever the hand is on the muscle.
    let index = nearest_bulge(&strap, at).unwrap_or_else(|| strap.bulge_at(at));
    let bulge = strap.bulges[index];
    let to = Bulge {
        at: bulge.at + along,
        radius: (bulge.radius + out).max(PINCH * strap.thickness),
        ..bulge
    };
    if melts(&strap, index, to.at) {
        strap.bulges.remove(index);
    } else {
        strap.set_bulge(index, to);
    }
    strap
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;
    use crate::clawed_arm;
    use std::path::Path;

    const REACH: f32 = 0.02;
    const ARM: &str = "creature arm { anatomy { bone limb {
        points = [(0, 0, 0), (0.4, 0, 0), (0.75, 0, 0)]
        radius = [0.06, 0.05, 0.035]
    } } }";

    fn camera(studio: &Studio) -> OrbitCamera {
        OrbitCamera::framing(studio.flesh().bounding_sphere())
    }

    /// Drags from a point to a point, both in the world.
    fn drag(studio: &mut Studio, from: Vec3, to: Vec3) -> Option<Strung> {
        drag_in(studio, &camera(studio), from, to)
    }

    fn drag_in(studio: &mut Studio, camera: &OrbitCamera, from: Vec3, to: Vec3) -> Option<Strung> {
        let [a, b] = [from, to].map(|p| camera.locate(p));
        let on_joint = studio.handle_near(camera, a, REACH).is_some();
        if !studio.strap_press(camera, a, REACH, on_joint) {
            return None;
        }
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let at = [0, 1].map(|k| a[k] + (b[k] - a[k]) * t);
            studio.strap_drag(camera, at);
        }
        Some(studio.strap_release())
    }

    fn open(name: &str) -> (Studio, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arm.flesh");
        std::fs::write(&path, ARM).unwrap();
        (reopen(&path), path)
    }

    fn reopen(path: &Path) -> Studio {
        Studio::open(Document::open(path).unwrap()).unwrap()
    }

    #[test]
    fn a_click_picks_a_muscle_up_and_makes_no_other() {
        let (mut studio, _) = open("picked-up");
        drag(&mut studio, Vec3::ZERO, Vec3::new(0.55, 0.01, 0.0));
        let camera = camera(&studio);
        let name = studio.picked_strap.clone().unwrap();
        let line = studio.strap_line(&name);
        // A press on a joint that goes nowhere.
        studio.deselect();
        let joint = camera.locate(Vec3::ZERO);
        assert!(studio.strap_press(&camera, joint, REACH, true));
        assert_eq!(studio.strap_release(), Strung::TooShort);
        assert_eq!(studio.armature.straps().len(), 1);
        // An end can be taken hold of without selecting the muscle first.
        let end = camera.locate(*line.last().unwrap());
        let ray = camera.ray(end[0], end[1]);
        assert!(studio.pick_strap_under(camera.eye(), ray));
        studio.deselect();
        assert!(studio.strap_press(&camera, end, REACH, false));
        let grab = studio.strap_grab.as_ref().unwrap();
        assert!(matches!(grab.work, Work::End { end: 1, .. }));
        assert_eq!(studio.picked_strap, Some(name));
        studio.strap_release();
        // Where it passes a joint, the one that is selected moves.
        let middle = camera.locate(line[line.len() / 2]);
        assert!(studio.is_on_strap(&camera, middle, REACH, true));
        studio.deselect();
        assert!(!studio.is_on_strap(&camera, middle, REACH, true));
    }

    #[test]
    fn a_muscle_is_strung_kneaded_undone_and_saved() {
        let (mut studio, path) = open("strung");
        let strung = drag(&mut studio, Vec3::ZERO, Vec3::new(0.55, 0.01, 0.0));
        assert_eq!(strung, Some(Strung::Fine));
        assert_eq!(studio.armature.straps().len(), 1);
        assert_eq!(&*studio.armature.straps()[0].name, "muscle1");
        let knots = studio.knots();
        assert_eq!(knots.iter().filter(|knot| knot.is_end).count(), 2);
        assert_eq!(knots.len(), 3);

        // Its flesh goes up and toward the far end with the hand.
        let first = studio.armature.straps()[0].clone();
        let belly = knots[1].at;
        let flesh = belly + Vec3::X * 0.045;
        drag(&mut studio, flesh, flesh + Vec3::new(0.08, 0.04, 0.0));
        let beefy = studio.armature.straps()[0].clone();
        assert_eq!(beefy.bulges.len(), 1);
        let [old, new] = [first.bulges[0], beefy.bulges[0]];
        assert!((new.radius - old.radius - 0.04).abs() < 0.004, "{new:?}");
        assert!((new.at - old.at - 0.08 / 0.55).abs() < 0.03, "{new:?}");

        // The same from farther off, because it has no other bulge.
        let near = studio.knots()[1].at + Vec3::X * 0.07;
        drag(&mut studio, near, near + Vec3::new(-0.05, 0.01, 0.0));
        let [bulge] = studio.armature.straps()[0].bulges[..] else {
            panic!("it has another bulge");
        };
        assert!(bulge.at < new.at - 0.05, "{bulge:?}");
        studio.undo();

        // Between its dots there is room for another one, until it is dragged into the first.
        let spare = studio.spare_knots(&camera(&studio), REACH)[0].at;
        drag(&mut studio, spare, spare + Vec3::Y * 0.01);
        assert_eq!(studio.armature.straps()[0].bulges.len(), 2);
        let second = studio.knots()[1].at;
        drag(&mut studio, second, second + Vec3::X * 0.25);
        assert_eq!(studio.armature.straps()[0].bulges.len(), 1);

        studio.save().unwrap();
        assert_eq!(reopen(&path).armature.straps(), studio.armature.straps());
        studio.undo();
        studio.undo();
        assert_eq!(studio.armature.straps()[0], beefy);
        studio.undo();
        studio.undo();
        assert!(studio.armature.straps().is_empty());
        studio.save().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ARM);
        studio.redo();
        assert_eq!(studio.armature.straps(), [first]);
        studio.save().unwrap();
        assert_eq!(reopen(&path).armature.straps(), studio.armature.straps());
        assert!(studio.strap_delete("muscle1"));
        studio.save().unwrap();
        assert!(reopen(&path).armature.straps().is_empty());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_dot_in_the_middle_steers_it() {
        let (_, path) = open("steer");
        std::fs::write(
            &path,
            "creature torso { anatomy {
                bone body { points = [(0, 0, 0), (0, 1, 0)]  radius = [0.3, 0.3] }
            } }"
            .replace("  ", "\n"),
        )
        .unwrap();
        let mut studio = reopen(&path);
        studio.set_mirror(true);
        let ends = [Vec3::new(0.12, 0.2, 0.27), Vec3::new(0.12, 0.8, 0.27)];
        let strap = Strap::between("a_left", &studio.flesh, ends).unwrap();
        let twin = strap.twin(&studio.armature).unwrap();
        let document = studio.document.as_mut().unwrap();
        let name = document.add_strap(&strap, Called::On(strap.side(&studio.armature)));
        let name: Arc<str> = name.unwrap().into();
        document.also(|document| document.add_strap(&twin, Called::TwinOf(&name)));
        document.release();
        studio.armature = document.build().armature.unwrap();
        studio.repose();
        studio.pick_muscle(&name);

        let camera = camera(&studio);
        let dot = studio.knots()[1].at;
        let to = camera.locate(dot + Vec3::X * 0.08);
        let at = camera.locate(dot);
        assert!(studio.is_on_path_dot(&camera, at, REACH));
        drag_in(&mut studio, &camera, dot, dot + Vec3::X * 0.08);
        let now = camera.locate(studio.knots()[1].at);
        assert!(
            (now[0] - to[0]).hypot(now[1] - to[1]) < 0.02,
            "{now:?} {to:?}"
        );
        // Its ends stay, and the other side does the same.
        for (knot, end) in [(0, ends[0]), (2, ends[1])] {
            assert!(studio.knots()[knot].at.distance(end) < 0.03);
        }
        let twin = studio.other(&name).unwrap();
        let [line, other] = [&name, &twin].map(|name| studio.strap_line(name));
        for (a, b) in line.iter().zip(&other) {
            assert!(flesh_kernel::mirrored(*a).distance(*b) < 1e-3, "{a} {b}");
        }
        studio.save().unwrap();
        let again = reopen(&path);
        for strap in again.armature.straps() {
            let line = again.strap_line(&strap.name);
            for (a, b) in line.iter().zip(studio.strap_line(&strap.name)) {
                assert!(a.distance(b) < 1e-3);
            }
        }
        studio.undo();
        assert!(studio.knots()[1].at.distance(dot) < 1e-4);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_end_moves_and_dials_are_one_step_each() {
        let (mut studio, path) = open("ends");
        drag(&mut studio, Vec3::ZERO, Vec3::new(0.55, 0.0, 0.0));
        let end = studio.knots()[2].at;
        drag(&mut studio, end, end + Vec3::X * 0.1);
        let moved = studio.knots()[2].at;
        assert!((moved.x - end.x - 0.1).abs() < 0.01, "{end} {moved}");
        let dials = studio.strap_dials();
        for value in [0.5, 0.7, 1.0] {
            studio.set_strap_dial(1, value);
        }
        studio.finish_strap_dial();
        studio.set_strap_dial(0, 2.0 * dials[0].value);
        studio.finish_strap_dial();
        studio.save().unwrap();
        let again = reopen(&path);
        assert_eq!(again.armature.straps()[0].flat, 1.0);
        assert!((size(&again.armature.straps()[0]) - 2.0 * dials[0].value).abs() < 2e-5);
        studio.undo();
        studio.undo();
        assert_eq!(studio.strap_dials(), dials);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn muscles_go_on_both_sides() {
        let (_, path) = open("both");
        std::fs::write(
            &path,
            "creature two { anatomy {
                bone body { points = [(0, 0, 0)]  radius = 0.1 }
                bone leg_left { parent = body  points = [(0.1, 0, 0), (0.5, 0, 0)]  radius = 0.05 }
                bone leg_right { parent = body  points = [(-0.1, 0, 0), (-0.5, 0, 0)]  radius = 0.05 }
            } }"
            .replace("  ", "\n"),
        )
        .unwrap();
        let mut studio = reopen(&path);
        studio.set_mirror(true);
        let ends = [Vec3::X * 0.1, Vec3::new(0.4, 0.01, 0.0)];
        assert_eq!(drag(&mut studio, ends[0], ends[1]), Some(Strung::Fine));
        let names = |studio: &Studio| -> Vec<_> {
            let straps = studio.armature.straps().iter();
            straps.map(|strap| strap.name.to_string()).collect()
        };
        assert_eq!(names(&studio), ["muscle1_left", "muscle1_right"]);
        let assert_even = |studio: &Studio| {
            let lines = ["muscle1_left", "muscle1_right"].map(|name| studio.strap_line(name));
            assert!(lines[0].len() > 2);
            for (a, b) in lines[0].iter().zip(&lines[1]) {
                assert!(flesh_kernel::mirrored(*a).distance(*b) < 5e-4, "{a} {b}");
            }
            let straps = studio.armature.straps();
            assert_eq!(straps[0].bulges, straps[1].bulges);
        };
        assert_even(&studio);
        // Either of them can be kneaded.
        let belly = studio.strap_line("muscle1_right")[1];
        drag(&mut studio, belly, belly + Vec3::new(-0.05, 0.04, 0.0));
        assert_even(&studio);
        assert!(size(&studio.armature.straps()[0]) > 0.04);
        let end = studio.knots().last().unwrap().at;
        drag(&mut studio, end, end + Vec3::X * 0.05);
        assert_even(&studio);
        studio.save().unwrap();
        assert_eq!(reopen(&path).armature.straps(), studio.armature.straps());

        studio.undo();
        studio.undo();
        assert!(size(&studio.armature.straps()[1]) < 0.03);
        assert_even(&studio);
        assert!(studio.strap_delete("muscle1_right"));
        studio.save().unwrap();
        assert!(reopen(&path).armature.straps().is_empty());
        studio.undo();
        assert_eq!(names(&studio).len(), 2);

        // One across the middle is its own other side.
        studio.undo();
        let ends = [Vec3::X * -0.1, Vec3::X * 0.1];
        let mut front = camera(&studio);
        (front.yaw, front.pitch) = (0.0, 0.0);
        drag_in(&mut studio, &front, ends[0], ends[1]);
        assert_eq!(names(&studio), ["muscle1"]);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_click_or_a_miss_strings_nothing() {
        let arm = clawed_arm();
        let mut studio = Studio::new(arm);
        let elbow = studio.handle_named("elbow").unwrap();
        let elbow = studio.handles()[elbow].position;
        assert_eq!(drag(&mut studio, elbow, elbow), Some(Strung::TooShort));
        let away = elbow + Vec3::Y * 3.0;
        assert_eq!(drag(&mut studio, elbow, away), Some(Strung::TooShort));
        assert!(studio.armature.straps().is_empty() && !studio.can_undo());
        // Bare flesh is for the other kind of muscle.
        let wrist = studio.handle_named("wrist").unwrap();
        let bare = elbow.lerp(studio.handles()[wrist].position, 0.5);
        assert_eq!(drag(&mut studio, bare, elbow), None);
    }
}
