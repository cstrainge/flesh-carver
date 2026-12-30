use std::sync::Arc;

use flesh_creature::Called;
use flesh_kernel::{Bulge, Field, Strap, Vec3};

use super::{
    Body, Change, Gizmo, Grip, Studio,
    carry::Carry,
    muscle_groups::{count_dial, step_dials, tuned},
    select::{dot, height_at, length, minus, plus},
};
use crate::{
    Dial, OrbitCamera,
    settings::{HANG_FREE, WRAP_AROUND},
};

/// How far from the middle of a selected muscle the skin still counts as its flesh, relative
/// to how thick it is.
const WITHIN: f32 = 1.4;
/// How far apart dots are at least for another between them, compared with the reach.
const ROOM: f32 = 2.5;
/// The same along the muscle, as a part of it.
const CLOSEST: f32 = 0.37;
/// Where along a straight muscle the handle is that steers it.
const BEND: f32 = 0.28;
/// A bend that takes a muscle no farther aside, relative to its length, goes.
const HAIR: f32 = 0.01;
/// The dials from here on are about all muscles of a group together.
pub(super) const COUNT: usize = 11;
/// The dial for how often one goes around the body, and how far that goes.
pub(super) const AROUND: usize = 7;
const TURNS: f32 = 3.0;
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
    pub kind: KnotKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnotKind {
    End(usize),
    Bulge(usize),
    /// There is no bulge yet, but a drag from here makes one.
    Spare(usize),
    /// Steers the muscle around things.
    Bend(usize),
    /// It runs straight here, but a drag from here steers it.
    SpareBend(usize),
    /// A drag from here makes a bulge thicker or thinner.
    Thick(usize),
    /// A drag from here makes all of it wider or narrower, and no thicker.
    Wide,
}

/// What a press takes hold of on the muscles that are selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuscleHold {
    Knot(KnotKind),
    Grip(Grip),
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
        /// How often it goes around that so far.
        around: f32,
    },
    End {
        end: usize,
        strap: Strap,
        /// The body without it.
        flesh: Field,
        carry: Carry,
    },
    /// The bar past the square.
    Wide {
        strap: Strap,
        pointer: [f32; 2],
        /// Multiplies a drag to get how much wider that is, next to how wide it is.
        pull: [f32; 2],
    },
    /// The square beside a bulge.
    Thick {
        strap: Strap,
        bulge: usize,
        pointer: [f32; 2],
        /// Multiplies a drag to get how much thicker that is, in meters.
        pull: [f32; 2],
    },
    Belly {
        /// As it was at first. Each move starts over from here.
        strap: Strap,
        /// How far along it the hand is.
        at: f32,
        hold: Hold,
        moved: bool,
    },
    /// One of its bulges, which only goes along it.
    Slide {
        strap: Strap,
        bulge: usize,
        slide: Slide,
    },
    /// One of its bends, to steer it around things.
    Path {
        strap: Strap,
        bend: usize,
        /// From there to its handle on the image. That stays, or the handle would get away
        /// from the hand.
        off: [f32; 2],
        /// The body without it.
        flesh: Field,
        /// Where it was at first, at rest.
        from: Vec3,
        carry: Carry,
    },
    /// A slider changes it.
    Tune,
}

/// How a hand moves a place along a muscle.
pub(crate) struct Slide {
    /// The muscle on the image as it was at first, from its start to its end.
    line: Vec<(f32, [f32; 2])>,
    /// Which of these places it is at.
    on: usize,
    /// From the pointer to it.
    hold: [f32; 2],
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
            .or_else(|| self.grab_bulge(camera, at, reach))
            .or_else(|| self.grab_belly(camera, at, on_joint))
            .or_else(|| {
                let from = self
                    .flesh
                    .raycast(camera.eye(), camera.ray(at[0], at[1]))
                    .filter(|_| on_joint)?;
                self.picked_strap = None;
                let flesh = self.flesh().clone();
                Some(Work::Draw {
                    from,
                    flesh,
                    around: 0.0,
                })
            });
        let Some(work) = work else {
            self.picked_strap = None;
            return false;
        };
        if let Work::End { strap, .. } = &work {
            self.picked_strap = Some(strap.name.clone());
        }
        self.take_hold(StrapGrab {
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
            let (name, _) = self.muscle_at(hit)?;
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
        self.take_end(camera, at, strap, end)
    }

    fn take_end(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        strap: &Strap,
        end: usize,
    ) -> Option<Work> {
        let flesh = self.flesh_without(strap)?;
        let place = match strap.ends[end].place(&flesh) {
            Some(place) => flesh.settle(flesh.in_pose(place)),
            None => self.strap_ends(strap)?[end],
        };
        Some(Work::End {
            end,
            strap: strap.clone(),
            carry: Carry::new(&flesh, camera, place, at),
            flesh,
        })
    }

    /// The body without one of its muscles.
    fn flesh_without(&self, strap: &Strap) -> Option<Field> {
        let mut bare = self.armature.clone();
        bare.remove_strap(&strap.name);
        bare.compile_posed(&self.pose).ok()
    }

    /// What of the selected muscles a press here takes hold of. It is always the nearest
    /// of what is in reach. With `makes`, only what makes something more of them.
    pub fn muscle_hold(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
        makes: bool,
    ) -> Option<MuscleHold> {
        if self.muscles().is_empty() {
            return None;
        }
        let gizmo = self.muscle_gizmo(camera).filter(|_| !makes);
        let knots = match makes {
            true => self.spare_knots(camera, reach),
            false => self.muscle_knots(camera, reach),
        };
        let knots = knots
            .into_iter()
            .map(|knot| (MuscleHold::Knot(knot.kind), camera.locate(knot.at)));
        let ends = self.muscle_ends(camera).into_iter().filter(|_| !makes);
        let tips = gizmo.iter().flat_map(Gizmo::ends);
        let grips = ends
            .chain(tips)
            .map(|(grip, at)| (MuscleHold::Grip(grip), at));
        let near = knots.chain(grips).filter_map(|(hold, place)| {
            let away = length(minus(place, at));
            (away < reach).then_some((hold, away))
        });
        // The first of those that are just as near, so that dots go before the gizmo.
        let near = near.min_by(|a, b| a.1.total_cmp(&b.1));
        near.map(|(hold, _)| hold)
            .or_else(|| Some(MuscleHold::Grip(gizmo?.grip_near(at, reach)?)))
    }

    /// The dots of a muscle that is selected alone, and the squares beside its bulges.
    pub fn muscle_knots(&self, camera: &OrbitCamera, reach: f32) -> Vec<Knot> {
        let mut knots = self.knots();
        let thick = self.thick_sides(camera, reach).into_iter();
        knots.extend(thick.map(|(bulge, at, _)| Knot {
            at,
            kind: KnotKind::Thick(bulge),
        }));
        let wide = self.wide_side(camera, reach);
        knots.extend(wide.map(|(at, ..)| Knot {
            at,
            kind: KnotKind::Wide,
        }));
        if !self.is_drawing_strap() {
            knots.extend(self.bend_knots(camera, reach, false));
        }
        knots
    }

    /// The squares that make each bulge thicker: where they are, and which way is thicker
    /// on the image.
    fn thick_sides(&self, camera: &OrbitCamera, reach: f32) -> Vec<(usize, Vec3, [f32; 2])> {
        let alone = self.picked_strap().filter(|_| self.muscles().len() == 1);
        let Some(strap) = alone else {
            return Vec::new();
        };
        let line = self.flesh().strap_line(&strap.name);
        let [right, up, _] = camera.axes();
        let sides = strap.bulges.iter().enumerate().filter_map(|(i, bulge)| {
            let on = line
                .iter()
                .position(|(at, _)| (at - bulge.at).abs() < 1e-3)?;
            let side = side_of(&line, bulge.at, camera);
            let at = line[on].1;
            let half = bulge.radius * (1.0 + 2.0 * strap.flat).sqrt();
            let off = half.max(ROOM * reach * height_at(camera, at));
            Some((i, at + (right * side[0] + up * side[1]) * off, side))
        });
        sides.collect()
    }

    /// The bar that makes all of it wider, past the square of its thickest bulge: where
    /// it is, which way is wider on the image, and how wide half of it is.
    fn wide_side(&self, camera: &OrbitCamera, reach: f32) -> Option<(Vec3, [f32; 2], f32)> {
        let strap = self.picked_strap()?;
        let radius = |i: usize| strap.bulges[i].radius;
        let sides = self.thick_sides(camera, reach).into_iter();
        let (bulge, there, side) = sides.max_by(|a, b| radius(a.0).total_cmp(&radius(b.0)))?;
        let [right, up, _] = camera.axes();
        let off = ROOM * reach * height_at(camera, there);
        let half = radius(bulge) * (1.0 + 2.0 * strap.flat).sqrt();
        Some((there + (right * side[0] + up * side[1]) * off, side, half))
    }

    /// Takes hold of a dot of the muscle that is selected alone.
    pub fn knot_press(
        &mut self,
        kind: KnotKind,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> bool {
        let Some(strap) = self.picked_strap().cloned() else {
            return false;
        };
        let work = match kind {
            KnotKind::End(end) => self.take_end(camera, at, &strap, end),
            KnotKind::Bulge(bulge) => self.take_bulge(camera, at, strap, bulge),
            KnotKind::Bend(bend) => {
                let handle = self.bend_handle(kind, camera, reach).unwrap_or(at);
                self.take_bend(camera, at, strap, bend, handle)
            }
            KnotKind::SpareBend(_) => {
                let mut spots = [false, true]
                    .into_iter()
                    .flat_map(|more| self.bend_spots(more));
                let along = spots.find(|(other, _)| *other == kind);
                along.and_then(|(_, along)| {
                    let mut strap = strap;
                    let bend = strap.add_bend(along);
                    let handle = self.bend_handle(kind, camera, reach).unwrap_or(at);
                    self.take_bend(camera, at, strap, bend, handle)
                })
            }
            KnotKind::Spare(gap) => {
                let spare = self.spare_bulges(camera, reach);
                spare.get(gap).and_then(|(along, _)| {
                    let mut strap = strap;
                    let bulge = strap.bulge_at(*along);
                    self.take_bulge(camera, at, strap, bulge)
                })
            }
            KnotKind::Wide => {
                let side = self.wide_side(camera, reach);
                side.map(|(place, way, half)| {
                    let rate = height_at(camera, place) / half.max(1e-6);
                    Work::Wide {
                        strap,
                        pointer: at,
                        pull: way.map(|way| way * rate),
                    }
                })
            }
            KnotKind::Thick(bulge) => {
                let sides = self.thick_sides(camera, reach);
                let side = sides.into_iter().find(|(i, ..)| *i == bulge);
                side.map(|(_, place, way)| {
                    let wide = (1.0 + 2.0 * strap.flat).sqrt();
                    let rate = height_at(camera, place) / wide;
                    Work::Thick {
                        strap,
                        bulge,
                        pointer: at,
                        pull: way.map(|way| way * rate),
                    }
                })
            }
        };
        let Some(work) = work else {
            return false;
        };
        self.take_hold(StrapGrab {
            before: self.body(),
            work,
        });
        true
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
        let away = |p: Vec3| length(minus(camera.locate(p), at));
        let ends = self.strap_ends(strap)?.map(away);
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
        let line = self.flesh().strap_line(&strap.name);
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
        self.path_dot(camera, at, reach).is_some()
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
            let (name, _) = self.muscle_at(hit?)?;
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
    /// Returns whether it did.
    pub fn pick_by_dot(
        &mut self,
        name: &str,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> bool {
        let is_near = self.is_near_dot(&self.dots_of(name), camera, at, reach);
        if is_near {
            self.pick_muscles(name);
        }
        is_near
    }

    /// Whether a drag from here moves a whole muscle.
    pub fn is_on_muscle(&self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let ray = camera.ray(at[0], at[1]);
        self.strap_under(camera.eye(), ray).is_some() || self.is_on_picked_flesh(camera, at)
    }

    /// Where along the muscle that is selected alone a point of the skin is, if it is on it.
    /// A soft one lies so deep that most of what shows is the limb.
    fn along_picked(&self, hit: Vec3) -> Option<f32> {
        let strap = self.picked_strap().filter(|_| self.muscles().len() == 1)?;
        let wide = (1.0 + 2.0 * strap.flat).sqrt();
        let line = self.flesh().strap_line(&strap.name);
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
            let on = self.muscle_at(hit);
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
        let mut line = self.flesh().strap_line(&strap.name);
        // The ends of a soft one are deep in the flesh, but their dots are on the skin.
        if let (Some([from, to]), [first, .., last]) = (self.strap_ends(strap), &mut line[..]) {
            (first.1, last.1) = (from, to);
        }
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
        if self.in_hand.has::<StrapGrab>() {
            return Vec::new();
        }
        let alone = self.picked_strap().filter(|_| self.muscles().len() == 1);
        let is_bent = alone.is_some_and(|strap| !strap.bends.is_empty());
        let bends = is_bent.then(|| self.bend_knots(camera, reach, true));
        let spare = self.spare_bulges(camera, reach).into_iter();
        let knots = spare.enumerate().map(|(gap, (_, at))| Knot {
            at,
            kind: KnotKind::Spare(gap),
        });
        knots.chain(bends.into_iter().flatten()).collect()
    }

    fn grab_bulge(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<Work> {
        let bulge = self.path_dot(camera, at, reach)?;
        self.take_bulge(camera, at, self.picked_strap()?.clone(), bulge)
    }

    fn take_bulge(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        strap: Strap,
        bulge: usize,
    ) -> Option<Work> {
        let along = strap.bulges.get(bulge)?.at;
        let line = self.flesh().strap_line(&strap.name);
        let slide = Slide::new(&line, along, camera, at)?;
        Some(Work::Slide {
            strap,
            bulge,
            slide,
        })
    }

    fn take_bend(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        strap: Strap,
        bend: usize,
        handle: [f32; 2],
    ) -> Option<Work> {
        let along = strap.bends.get(bend)?.at;
        let place = place_on(&self.flesh().strap_line(&strap.name), along)?;
        let off = minus(handle, camera.locate(place));
        let flesh = self.flesh_without(&strap)?;
        let place = flesh.settle(place);
        Some(Work::Path {
            strap,
            bend,
            off,
            from: flesh.at_rest(place),
            carry: Carry::new(&flesh, camera, place, at),
            flesh,
        })
    }

    /// Where along the muscle that is selected alone it can be steered, and by what. One
    /// that runs straight has one such place. With `more` there is one on either side of
    /// each bend too.
    fn bend_spots(&self, more: bool) -> Vec<(KnotKind, f32)> {
        let Some(strap) = self.picked_strap().filter(|_| self.muscles().len() == 1) else {
            return Vec::new();
        };
        if strap.bends.is_empty() {
            return vec![(KnotKind::SpareBend(0), BEND)];
        }
        let ats: Vec<_> = strap.bends.iter().map(|bend| bend.at).collect();
        if !more {
            let bends = ats.into_iter().enumerate();
            return bends.map(|(i, at)| (KnotKind::Bend(i), at)).collect();
        }
        let ends: Vec<_> = [0.0].into_iter().chain(ats).chain([1.0]).collect();
        let gaps = ends.windows(2).enumerate();
        let gaps = gaps.filter(|(_, ends)| ends[1] - ends[0] > CLOSEST);
        gaps.map(|(i, ends)| (KnotKind::SpareBend(i), 0.5 * (ends[0] + ends[1])))
            .collect()
    }

    /// Where one of the handles that steer it is on the image.
    fn bend_handle(&self, kind: KnotKind, camera: &OrbitCamera, reach: f32) -> Option<[f32; 2]> {
        let mut knots = [false, true]
            .into_iter()
            .flat_map(|more| self.bend_knots(camera, reach, more));
        let knot = knots.find(|knot| knot.kind == kind)?;
        Some(camera.locate(knot.at))
    }

    /// The handles that steer the muscle that is selected alone. They are on it, but stand
    /// off to the side where they would be in the way of its dots.
    pub fn bend_knots(&self, camera: &OrbitCamera, reach: f32, more: bool) -> Vec<Knot> {
        let spots = self.bend_spots(more);
        let Some(strap) = self.picked_strap().filter(|_| !spots.is_empty()) else {
            return Vec::new();
        };
        let line = self.flesh().strap_line(&strap.name);
        let dots = self.knots();
        let dots: Vec<_> = dots.iter().map(|dot| camera.locate(dot.at)).collect();
        let [right, up, _] = camera.axes();
        let held = self
            .in_hand
            .get::<StrapGrab>()
            .and_then(|grab| match &grab.work {
                Work::Path { bend, off, .. } => Some((*bend, *off)),
                _ => None,
            });
        let knots = spots.into_iter().filter_map(|(kind, along)| {
            let at = place_on(&line, along)?;
            let here = camera.locate(at);
            if let Some((bend, off)) = held
                && kind == KnotKind::Bend(bend)
            {
                let at = at + (right * off[0] + up * off[1]) * height_at(camera, at);
                return Some(Knot { at, kind });
            }
            let near = dots.iter().map(|dot| length(minus(*dot, here)));
            let near = near.fold(f32::INFINITY, f32::min);
            let off = ((ROOM * reach).powi(2) - near * near).max(0.0).sqrt();
            // The square that makes it thicker is on the other side.
            let side = side_of(&line, along, camera).map(|side| -side * off);
            let away = (right * side[0] + up * side[1]) * height_at(camera, at);
            Some(Knot {
                at: at + away,
                kind,
            })
        });
        knots.collect()
    }

    fn grab_belly(&mut self, camera: &OrbitCamera, at: [f32; 2], on_joint: bool) -> Option<Work> {
        let ray = camera.ray(at[0], at[1]);
        let hit = self.seen().raycast(camera.eye(), ray)?;
        let picked = || {
            let along = self.along_picked(hit)?;
            Some((self.picked_strap.as_deref()?, along))
        };
        let (name, along) = self.muscle_at(hit).or_else(picked)?;
        // From a joint a new one starts, unless this is what is being worked on.
        if on_joint && self.picked_strap.as_deref() != Some(name) {
            return None;
        }
        let strap = self.strap_named(name)?.clone();
        let hold = Hold::new(self.flesh(), name, along, hit, at, camera)?;
        self.picked_strap = Some(strap.name.clone());
        Some(Work::Belly {
            strap,
            at: along,
            hold,
            moved: false,
        })
    }

    /// Brings what is in hand to the pointer. Ends and bulges stay on the skin they are on,
    /// unless they `leap` to what is under it.
    pub fn strap_drag(&mut self, camera: &OrbitCamera, to: [f32; 2], leaps: bool) {
        let Some(mut grab) = self.in_hand.take::<StrapGrab>() else {
            return;
        };
        let on = |flesh: &Field| flesh.raycast(camera.eye(), camera.ray(to[0], to[1]));
        match &mut grab.work {
            Work::Draw {
                from,
                flesh,
                around,
            } => {
                // Off the body there is nothing to hold on to.
                let strap = on(flesh).and_then(|to| Strap::between(NEW, flesh, [*from, to]));
                let strap = strap.map(|mut strap| {
                    // It goes around the body the way that the hand went.
                    strap.around = *around;
                    self.armature.rewind(&mut strap, None, flesh);
                    *around = strap.around;
                    strap
                });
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
            Work::End {
                end,
                strap,
                flesh,
                carry,
            } => {
                let to = carry.to(flesh, camera, to, leaps);
                if strap.move_end(*end, flesh, to) {
                    self.show_strap(strap);
                }
            }
            Work::Wide {
                strap,
                pointer,
                pull,
            } => {
                let wider = 1.0 + dot(minus(to, *pointer), *pull);
                self.show_strap(&widened(strap, wider));
            }
            Work::Thick {
                strap,
                bulge,
                pointer,
                pull,
            } => {
                let mut thick = strap.clone();
                let old = strap.bulges[*bulge];
                let radius = old.radius + dot(minus(to, *pointer), *pull);
                let radius = radius.max(PINCH * strap.thickness);
                thick.set_bulge(*bulge, Bulge { radius, ..old });
                self.show_strap(&thick);
            }
            Work::Slide {
                strap,
                bulge,
                slide,
            } => {
                let mut slid = strap.clone();
                let old = strap.bulges[*bulge];
                let at = slide.to(to);
                if melts(strap, *bulge, at) {
                    slid.bulges.remove(*bulge);
                } else {
                    slid.set_bulge(*bulge, Bulge { at, ..old });
                }
                self.show_strap(&slid);
            }
            Work::Path {
                strap,
                bend,
                off: _,
                flesh,
                from,
                carry,
            } => {
                let to = flesh.at_rest(carry.to(flesh, camera, to, leaps));
                let mut steered = strap.clone();
                let winding = self.armature.winding(strap, flesh);
                if steered.steer(*bend, flesh, winding.as_ref(), [*from, to]) {
                    self.show_strap(&steered);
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
        self.take_hold(grab);
    }

    /// Lets go of a muscle.
    pub fn strap_release(&mut self) -> Strung {
        let Some(grab) = self.in_hand.take::<StrapGrab>() else {
            return Strung::Fine;
        };
        let is_new = matches!(grab.work, Work::Draw { .. });
        if let Work::Path { strap, bend, .. } = &grab.work {
            // Back where it runs straight anyway it steers nothing.
            // A click on a spare handle has made none yet.
            let now = self.strap_named(&strap.name);
            let now = now.filter(|now| now.bends.len() == strap.bends.len());
            let straight = now.and_then(|now| {
                let mut without = now.clone();
                let bend = without.bends.remove(*bend);
                let off = bend.aside - without.aside(bend.at);
                (off.abs() < HAIR).then_some(without)
            });
            if let Some(strap) = straight {
                self.show_strap(&strap);
            }
        }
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
        self.did(Change::Shape(grab.before));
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
        self.did(Change::Shape(before));
        self.repose();
        true
    }

    /// The strung muscle at a point on the skin, and how far along it that is. One that is
    /// sunk counts as if it lay on top, so that it can still be found by a click.
    fn muscle_at(&self, p: Vec3) -> Option<(&str, f32)> {
        let flesh = self.flesh();
        let nearest = |part: &flesh_kernel::Part| part.posed.distance(p).value;
        if let Some(on_top) = flesh.strap_at(p) {
            return Some(on_top);
        }
        let deep = self.armature.straps().iter();
        let deep: Vec<_> = deep.filter(|strap| strap.deep > 0.0).collect();
        if deep.is_empty() {
            return None;
        }
        let bare = flesh.parts().iter().map(nearest);
        let bare = bare.fold(f32::INFINITY, f32::min);
        let sunk = flesh.parts().iter().filter_map(|part| {
            let (name, piece) = part.name.split_once("/strap/")?;
            let strap = deep.iter().find(|strap| *strap.name == *name)?;
            let t = part.posed.coords(p).t;
            let away = nearest(part) - strap.sunk(part.rest.radius(t));
            (away < bare).then_some((&*strap.name, piece, t, away))
        });
        let (name, piece, t, _) = sunk.min_by(|a, b| a.3.total_cmp(&b.3))?;
        let line = flesh.strap_line(name);
        let piece: usize = piece.parse().ok()?;
        let (from, to) = (line.get(piece)?.0, line.get(piece + 1)?.0);
        Some((name, from + (to - from) * t))
    }

    /// The strung muscle whose flesh a ray hits first.
    pub fn strap_under(&self, origin: Vec3, ray: Vec3) -> Option<Arc<str>> {
        let hit = self.seen().raycast(origin, ray)?;
        self.muscle_at(hit).map(|(name, _)| name.into())
    }

    /// The one that goes along with it on the other side, if the mirror is on.
    pub fn other_strap(&self, name: &str) -> Option<Arc<str>> {
        self.other(name)
    }

    /// A few points along a strung muscle.
    pub fn strap_line(&self, name: &str) -> Vec<Vec3> {
        let line = self.flesh().strap_line(name);
        line.into_iter().map(|(_, at)| at).collect()
    }

    /// The ends and the bulges of the muscle that was in hand last.
    pub fn knots(&self) -> Vec<Knot> {
        if self.muscles().len() > 1 {
            return Vec::new();
        }
        match (self.is_drawing_strap(), &self.picked_strap) {
            (true, _) => self.knots_of(NEW),
            (false, Some(name)) => self.knots_of(name),
            (false, None) => Vec::new(),
        }
    }

    pub fn has_strap_in_hand(&self) -> bool {
        self.in_hand.has::<StrapGrab>()
    }

    fn is_drawing_strap(&self) -> bool {
        let grab = self.in_hand.get::<StrapGrab>();
        grab.is_some_and(|grab| matches!(grab.work, Work::Draw { .. }))
    }

    /// Where a muscle holds on, on the skin. Its line starts and ends below that, and would
    /// lag behind the hand on a round limb.
    pub(super) fn strap_ends(&self, strap: &Strap) -> Option<[Vec3; 2]> {
        let end = |end: usize| {
            let root = &strap.ends[end];
            let Some(home) = self.flesh().part(&root.home) else {
                // A hard part has no flesh that would tell, but the muscle still ends there.
                let line = self.strap_line(&strap.name);
                return [line.first(), line.last()][end].copied();
            };
            Some(home.to_posed(root.place(self.flesh())?))
        };
        Some([end(0)?, end(1)?])
    }

    fn knots_of(&self, name: &str) -> Vec<Knot> {
        let Some(strap) = self.strap_named(name) else {
            return Vec::new();
        };
        let line = self.flesh().strap_line(&strap.name);
        let ends = self.strap_ends(strap);
        // Joints that it passes are on the line too, but there is nothing to grab.
        let bulge = |at: f32| {
            let mut bulges = strap.bulges.iter();
            bulges.position(|bulge| (bulge.at - at).abs() < 1e-3)
        };
        let last = line.len().saturating_sub(1);
        let knots = line.iter().enumerate().map(|(i, (at, place))| {
            let kind = match i {
                0 => KnotKind::End(0),
                _ if i == last => KnotKind::End(1),
                _ => KnotKind::Bulge(bulge(*at)?),
            };
            let at = match (kind, ends) {
                (KnotKind::End(end), Some(ends)) => ends[end],
                _ => *place,
            };
            Some(Knot { at, kind })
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
            dial("Depth", strap.deep, [0.0, 1.0]),
            dial("Tone", strap.tone, [0.0, 1.0]),
            dial("Soft", strap.soft, [0.0, 1.0]),
            dial("Tendon", strap.taut, [0.0, 1.0]),
            dial(HANG_FREE, strap.free, [0.0, 1.0]),
            around_dial(strap.around),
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
        if !self.in_hand.has::<StrapGrab>() {
            self.take_hold(StrapGrab {
                before: self.body(),
                work: Work::Tune,
            });
        }
        strap = tuned(&strap, index, value.max(0.001) / size(&strap), value);
        if index == AROUND {
            self.wrap(&mut strap);
        }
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
        let strap = &self.rewound(strap);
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
    /// A changed muscle that goes around the body as it did, wherever its ends are now.
    pub(super) fn rewound(&self, strap: &Strap) -> Strap {
        let mut strap = strap.clone();
        if let Some(old) = self.strap_named(&strap.name)
            && old.ends != strap.ends
        {
            self.armature.rewind(&mut strap, Some(old), self.flesh());
        }
        strap
    }

    /// Brings how often one goes around the body, as a dial has it, to what its ends allow.
    pub(super) fn wrap(&self, strap: &mut Strap) {
        strap.wind(strap.around);
        if strap.around != 0.0 {
            self.armature.rewind(strap, None, self.flesh());
        }
    }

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
            bends: strap.mirrored_bends(),
            around: -strap.around,
            ..strap.clone()
        })
    }
}

/// How often a muscle goes around the body. One that already goes around more can keep that.
pub(super) fn around_dial(around: f32) -> Dial {
    let most = TURNS.max(around.abs());
    Dial {
        label: WRAP_AROUND.to_owned(),
        value: around,
        range: [-most, most],
    }
}

impl Slide {
    /// How many places there are.
    const PLACES: usize = 400;

    pub(crate) fn new(
        line: &[(f32, Vec3)],
        along: f32,
        camera: &OrbitCamera,
        pointer: [f32; 2],
    ) -> Option<Self> {
        let on = (along * Self::PLACES as f32).round() as usize;
        let places = (0..=Self::PLACES).map(|i| {
            // Where it is now is one of them, so that a hand that stays there changes nothing.
            let along = match i == on {
                true => along,
                false => i as f32 / Self::PLACES as f32,
            };
            Some((along, camera.locate(place_on(line, along)?)))
        });
        let line: Vec<_> = places.collect::<Option<_>>()?;
        let hold = minus(line.get(on)?.1, pointer);
        Some(Self { line, on, hold })
    }

    /// How far along the muscle it is with the pointer at `to`. What the hand does across
    /// the muscle does not count.
    pub(crate) fn to(&mut self, to: [f32; 2]) -> f32 {
        let goal = plus(to, self.hold);
        let away = |i: &usize| length(minus(self.line[*i].1, goal));
        loop {
            // Only as far as it goes there from here, and not to where the muscle comes by
            // again.
            let near = self.on.saturating_sub(20)..=(self.on + 20).min(Self::PLACES);
            let next = near.min_by(|a, b| away(a).total_cmp(&away(b)));
            let next = next.unwrap_or(self.on);
            if away(&next) >= away(&self.on) {
                return self.line[self.on].0;
            }
            self.on = next;
        }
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

/// The place this far along a muscle, given its line.
fn place_on(line: &[(f32, Vec3)], along: f32) -> Option<Vec3> {
    let ends = line.windows(2).find(|ends| ends[1].0 >= along)?;
    let [(a, from), (b, to)] = [ends[0], ends[1]];
    Some(from.lerp(to, ((along - a) / (b - a).max(1e-6)).clamp(0.0, 1.0)))
}

/// The direction on the image that is square to a muscle this far along, to its right.
fn side_of(line: &[(f32, Vec3)], along: f32, camera: &OrbitCamera) -> [f32; 2] {
    let place = |along: f32| place_on(line, along.clamp(0.0, 1.0)).map(|p| camera.locate(p));
    let ends = place(along - 0.1).zip(place(along + 0.1));
    let way = ends.map_or([0.0; 2], |(before, after)| minus(after, before));
    let long = length(way);
    match long > 1e-4 {
        true => [way[1] / long, -way[0] / long],
        false => [1.0, 0.0],
    }
}

/// A muscle that is this many times as wide and just as thick, as far as that goes: from a round
/// cord to the broadest band.
fn widened(strap: &Strap, by: f32) -> Strap {
    let aspect = 1.0 + 2.0 * strap.flat;
    let by = (aspect * by).clamp(1.0, 3.0) / aspect;
    let mut strap = strap.clone();
    strap.flat = ((aspect * by - 1.0) / 2.0).clamp(0.0, 1.0);
    // A flat one is as much flesh as a round one with the same radius.
    let more = by.sqrt();
    strap.thickness *= more;
    for bulge in &mut strap.bulges {
        bulge.radius *= more;
    }
    strap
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
            studio.strap_drag(camera, at, false);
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
        let grab = studio.in_hand.get::<StrapGrab>().unwrap();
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
        assert_eq!(
            knots
                .iter()
                .filter(|knot| matches!(knot.kind, KnotKind::End(_)))
                .count(),
            2
        );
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
        let camera = camera(&studio);
        let spare = studio.spare_knots(&camera, REACH)[0];
        let at = camera.locate(spare.at);
        assert!(studio.knot_press(spare.kind, &camera, at, REACH));
        studio.strap_drag(&camera, [at[0], at[1] + 0.02], false);
        studio.strap_release();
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
    fn its_bulge_slides_and_its_bends_steer_it() {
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
        let bend = |studio: &Studio| {
            let mut knots = studio.muscle_knots(&camera, REACH).into_iter();
            let is_bend =
                |knot: &Knot| matches!(knot.kind, KnotKind::Bend(_) | KnotKind::SpareBend(_));
            knots.find(is_bend).unwrap()
        };
        let steer = |studio: &mut Studio, by: Vec3| {
            let from = bend(studio);
            let [a, b] = [from.at, from.at + by].map(|p| camera.locate(p));
            assert!(studio.knot_press(from.kind, &camera, a, REACH));
            for i in 1..=8 {
                let t = i as f32 / 8.0;
                studio.strap_drag(&camera, [0, 1].map(|k| a[k] + (b[k] - a[k]) * t), false);
            }
            studio.strap_release();
        };
        let named = |studio: &Studio| studio.strap_named(&name).unwrap().clone();
        let to = camera.locate(bend(&studio).at + Vec3::X * 0.08);
        let straight = named(&studio);
        steer(&mut studio, Vec3::X * 0.08);
        assert_eq!(named(&studio).bends.len(), 1);
        assert_eq!(named(&studio).bulges, straight.bulges);
        let now = camera.locate(bend(&studio).at);
        assert!(
            (now[0] - to[0]).hypot(now[1] - to[1]) < 0.02,
            "{now:?} {to:?}"
        );
        // A sloppy hand on the bulge only slides it, back and forth and also past the bend.
        for by in [(0.1, 0.2), (-0.15, -0.3), (0.12, -0.25), (-0.1, 0.35)] {
            let old = named(&studio);
            let dot = studio.knots();
            let dot = dot.iter().find(|knot| knot.kind == KnotKind::Bulge(0));
            let dot = dot.unwrap().at;
            assert!(studio.is_on_path_dot(&camera, camera.locate(dot), REACH));
            drag_in(&mut studio, &camera, dot, dot + Vec3::new(by.0, by.1, 0.0));
            let new = named(&studio);
            assert_eq!((&new.bends, &new.ends), (&old.bends, &old.ends));
            let went = new.bulges[0].at - old.bulges[0].at;
            assert!(went.abs() > 0.1 && went * by.1 > 0.0, "{by:?}: {went}");
        }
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
        for _ in 0..5 {
            studio.undo();
        }
        assert_eq!(named(&studio), straight);

        // Wider is not thicker, on both sides of the body.
        let looks = |studio: &Studio, name: &str| {
            let strap = studio.strap_named(name).unwrap();
            let aspect = (1.0 + 2.0 * strap.flat).sqrt();
            let radius = strap.bulges[0].radius;
            [radius * aspect, radius / aspect]
        };
        let [wide, deep] = looks(&studio, &name);
        let (bar, way, _) = studio.wide_side(&camera, REACH).unwrap();
        let from = camera.locate(bar);
        assert!(studio.knot_press(KnotKind::Wide, &camera, from, REACH));
        let by = 0.4 * wide / height_at(&camera, bar);
        studio.strap_drag(&camera, [0, 1].map(|k| from[k] + way[k] * by), false);
        studio.strap_release();
        for name in [&name, &twin] {
            let now = looks(&studio, name);
            assert!((now[0] / wide - 1.4).abs() < 0.02 && (now[1] / deep - 1.0).abs() < 0.02);
        }
        studio.undo();
        assert_eq!(named(&studio), straight);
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
