use std::{f32::consts::FRAC_1_SQRT_2, sync::Arc};

use flesh_kernel::{Field, Pattern, Plate, PosedPlate, Vec3};

use super::{Body, Studio, plates::FEEL};
use crate::OrbitCamera;

/// How long the gizmo's arrows are, in window heights.
pub(super) const ARROW: f32 = 0.085;
/// The part of an arrow next to the middle that is left out. What is under the pointer there
/// goes along in a loose drag.
const LOOSE: f32 = 0.35;
/// Points on an arrow that follows the skin.
const BENDS: usize = 8;
/// The smallest that the ring gets, in window heights, and how far it stays off the plate.
const RING: f32 = 0.115;
const ROOM: f32 = 1.2;
/// The ring stays on the screen when the plate does not.
const WIDEST: f32 = 0.4;
/// An arrow that points at the eye or away still moves things at this rate, compared
/// with one seen from the side.
pub(super) const FLATTEST: f32 = 0.35;
/// The pointer has to go this far before anything moves, in window heights. A click
/// only selects.
pub(super) const SHAKE: f32 = 0.004;
/// How much bigger or smaller one drag makes a plate.
const SIZES: [f32; 2] = [0.1, 10.0];

/// A part of the gizmo that can be grabbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// Moves it over the skin, along the limb.
    Along,
    /// Moves it over the skin, around the limb.
    Around,
    /// Pulls it out of the body or pushes it in.
    Out,
    Turn,
    Size,
    /// Swings a whole limb to where it points. A solid one gets longer or shorter as well.
    Aim,
    /// Makes a solid limb thicker or thinner.
    Thick,
    /// Bends the middle of a solid limb out.
    Hook,
    /// Moves it wherever the pointer goes.
    Middle,
    /// Moves one corner of the outline.
    Corner(usize),
    /// Puts a new corner between this one and the next.
    Between(usize),
    /// Moves a hole in the plate.
    Hole(usize),
    /// Moves the place where several muscles start, or where they end.
    End(usize),
}

/// What to grab for exact moves, on the image: in window heights from its middle.
#[derive(Clone, Debug)]
pub struct Gizmo {
    pub middle: [f32; 2],
    /// Along, around and out, as far as it can go there. Each starts in the middle.
    pub arrows: Vec<(Grip, Vec<[f32; 2]>)>,
    /// How big the ring is that turns it, if it can turn.
    pub ring: Option<f32>,
    /// The square that sizes it.
    pub knob: [f32; 2],
    /// The dot that swings it, if it is a whole limb.
    pub aim: Option<[f32; 2]>,
    /// More dots, each for a single thing.
    pub dots: Vec<(Grip, [f32; 2])>,
}

/// A corner of the selected plate, or a place for a new one.
#[derive(Clone, Copy, Debug)]
pub struct CornerDot {
    pub grip: Grip,
    pub at: [f32; 2],
    /// Whether letting go removes it.
    pub is_doomed: bool,
    pub is_sharp: bool,
}

/// The selected plate, in the hand.
pub(super) struct SelectGrab {
    before: Body,
    name: Arc<str>,
    work: Work,
    /// As it was at first. It changes only while it slides.
    pattern: Pattern,
    /// The body without plates, to drag things over.
    skin: Field,
    from: [f32; 2],
    /// From the pointer to what it holds.
    hold: [f32; 2],
    has_moved: bool,
    grip: Option<Grip>,
    /// Where a corner that is about to go is held.
    doomed: Option<[f32; 2]>,
    /// The parts that letting go cuts the plate into, and from where to where.
    halves: Option<([Plate; 2], [Vec3; 2])>,
}

enum Work {
    Slide,
    /// Along the skin. `way` is a unit vector at rest, and `pull` says how many meters
    /// a drag goes.
    Walk {
        way: Vec3,
        pull: [f32; 2],
    },
    Push {
        depth: f32,
        pull: [f32; 2],
    },
    Turn {
        pull: [f32; 2],
        side: f32,
    },
    Size,
    Corner {
        index: usize,
        is_new: bool,
        /// Where the corners next to it are.
        neighbors: [[f32; 2]; 2],
        /// The other corners of the rim, to cut the plate in two.
        across: Vec<(usize, [f32; 2])>,
        reach: f32,
    },
    Hole {
        index: usize,
        /// Where the pointer was, in the plate's frame.
        from: Vec3,
    },
}

pub(super) fn minus(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

pub(super) fn plus(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

pub(super) fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

pub(super) fn length(a: [f32; 2]) -> f32 {
    a[0].hypot(a[1])
}

/// Multiplies a drag to get how far it turns a ring that faces the camera, counterclockwise. It runs straight on the way that the ring goes where it was grabbed.
pub(super) fn pull_around(middle: [f32; 2], at: [f32; 2]) -> [f32; 2] {
    let out = minus(at, middle);
    let square = dot(out, out).max(1e-6);
    [-out[1] / square, out[0] / square]
}

/// Which way something on the skin turns so that it follows the pointer: 1 if its outside
/// faces the camera, and -1 if it is seen from behind.
pub(super) fn side_seen(skin: &Field, pattern: &Pattern, camera: &OrbitCamera) -> f32 {
    let middle = pattern.middle();
    let at = skin.in_pose(middle);
    let out = skin.in_pose(middle + 1e-3 * skin.normal_at_rest(middle)) - at;
    if out.dot(camera.eye() - at) < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// The part of an arrow that can be seen and grabbed, without what is next to the middle.
pub(crate) fn shaft(line: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let long = |ends: &[[f32; 2]]| length(minus(ends[1], ends[0]));
    let mut skip = LOOSE * line.windows(2).map(long).sum::<f32>();
    for (i, ends) in line.windows(2).enumerate() {
        let span = long(ends);
        if skip < span {
            let way = minus(ends[1], ends[0]).map(|side| side * skip / span);
            let mut rest = line[i..].to_vec();
            rest[0] = plus(ends[0], way);
            return rest;
        }
        skip -= span;
    }
    line.to_vec()
}

/// How far a point is from a line through points.
fn away(line: &[[f32; 2]], at: [f32; 2]) -> f32 {
    let spans = line.windows(2).map(|ends| {
        let (span, to) = (minus(ends[1], ends[0]), minus(at, ends[0]));
        let t = (dot(to, span) / dot(span, span).max(1e-12)).clamp(0.0, 1.0);
        length(minus(to, [span[0] * t, span[1] * t]))
    });
    spans.fold(f32::INFINITY, f32::min)
}

/// Meters at a point for one window height.
pub(super) fn height_at(camera: &OrbitCamera, p: Vec3) -> f32 {
    2.0 * OrbitCamera::HALF_HEIGHT * (p - camera.eye()).dot(camera.axes()[2]).max(1e-3)
}

/// Multiplies a drag to get how far it goes along an arrow, in meters.
pub(super) fn pull_along(camera: &OrbitCamera, at: Vec3, arrow: &[[f32; 2]]) -> [f32; 2] {
    let (Some(first), Some(next)) = (arrow.first(), arrow.get(1)) else {
        return [0.0; 2];
    };
    let span = minus(*next, *first);
    let long = length(span).max(1e-6);
    // It is this much shorter than seen from the side.
    let flat = long * (arrow.len() - 1) as f32 / ARROW;
    let rate = height_at(camera, at) / flat.clamp(FLATTEST, 1.0) / long;
    [span[0] * rate, span[1] * rate]
}

/// The corners before and after one, around the rim or the same hole.
fn beside(plate: &Plate, index: usize) -> [usize; 2] {
    let mut loops = plate.loops().into_iter();
    let part = loops.find(|part| part.contains(&index)).unwrap_or(0..1);
    let (count, at) = (part.len(), index.saturating_sub(part.start));
    [at + count - 1, at + 1].map(|i| part.start + i % count)
}

/// Where the pointer is on the plane through a plate, in its frame.
fn on_plane(plate: &PosedPlate, camera: &OrbitCamera, at: [f32; 2]) -> Vec3 {
    let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
    let out = plate.out();
    // Seen from the side, it would run off to nowhere.
    let steep = ray.dot(out).min(-0.1);
    plate.inside(eye + ray * ((plate.origin - eye).dot(out) / steep))
}

impl Gizmo {
    /// Where to take hold of a part of it.
    #[cfg(test)]
    pub(super) fn place(&self, grip: Grip) -> Option<[f32; 2]> {
        match grip {
            Grip::Middle => Some(self.middle),
            Grip::Aim => self.aim,
            Grip::Size => Some(self.knob),
            Grip::Thick | Grip::Hook => {
                let dot = self.dots.iter().find(|(other, _)| *other == grip);
                dot.map(|(_, at)| *at)
            }
            Grip::Turn => Some(minus(self.middle, [self.ring?, 0.0])),
            _ => {
                let (_, line) = self.arrows.iter().find(|(other, _)| *other == grip)?;
                line.last().copied()
            }
        }
    }

    /// The knob or the tip of an arrow at a point of the image.
    pub(super) fn end_near(&self, at: [f32; 2], reach: f32) -> Option<Grip> {
        if length(minus(self.knob, at)) < reach {
            return Some(Grip::Size);
        }
        if self.aim.is_some_and(|aim| length(minus(aim, at)) < reach) {
            return Some(Grip::Aim);
        }
        let dots = self
            .dots
            .iter()
            .map(|(grip, dot)| (*grip, away(&[*dot, *dot], at)));
        let dot = dots.filter(|(_, away)| *away < reach);
        if let Some((grip, _)) = dot.min_by(|a, b| a.1.total_cmp(&b.1)) {
            return Some(grip);
        }
        let tip = self.arrows.iter().find(|(_, line)| {
            line.last()
                .is_some_and(|tip| length(minus(*tip, at)) < reach)
        });
        tip.map(|(grip, _)| *grip)
    }

    /// The knob and the tips of the arrows.
    pub(super) fn ends(&self) -> impl Iterator<Item = (Grip, [f32; 2])> {
        let tips = self.arrows.iter();
        let tips = tips.filter_map(|(grip, line)| Some((*grip, *line.last()?)));
        tips.chain([(Grip::Size, self.knob)])
    }

    /// Whatever is at a point of the image.
    pub(super) fn grip_near(&self, at: [f32; 2], reach: f32) -> Option<Grip> {
        let end = self.end_near(at, reach);
        let from_middle = length(minus(self.middle, at));
        // Right in the middle, all of them meet. That is for a loose drag, and so is all
        // beside the arrows.
        if end.is_some() || from_middle < reach {
            return end;
        }
        let near = |line: &[[f32; 2]]| away(line, at) < 0.5 * reach;
        let arrow = self.arrows.iter().find(|(_, line)| near(&shaft(line)));
        let ring = self.ring.filter(|r| (from_middle - r).abs() < 0.6 * reach);
        arrow
            .map(|(grip, _)| *grip)
            .or_else(|| ring.map(|_| Grip::Turn))
    }
}

impl Studio {
    /// Selects a plate that is there.
    pub fn pick_plate(&mut self, name: Arc<str>) {
        self.picked = Some(name);
        self.picked_strap = None;
    }

    /// The middle of the plates, muscles and joints that are selected, if any. A joint that
    /// is selected alone is not known here.
    pub fn held_middle(&self) -> Option<Vec3> {
        let mut marks = self.group_marks();
        marks.extend(self.muscles().iter().map(|muscle| self.strap_line(muscle)));
        if marks.is_empty() {
            let plate = || Some(self.flesh().plate(self.picked()?)?.origin);
            let strap = || Some(self.strap_line(&self.picked_strap()?.name));
            marks.extend(plate().map(|at| vec![at]).or_else(strap));
        }
        let middles = marks.iter().filter(|mark| !mark.is_empty());
        let middles = middles.map(|mark| mark.iter().sum::<Vec3>() / mark.len() as f32);
        let middles: Vec<Vec3> = middles.collect();
        let count = middles.len() as f32;
        (count > 0.0).then(|| middles.into_iter().sum::<Vec3>() / count)
    }

    /// Inside of what is in the middle of the image, or as deep as what is closest to it. Of
    /// something much deeper than the image is high, such as a body under a head seen from
    /// above, it is no further in than what the image shows is wide.
    pub fn framed_middle(&self, camera: &OrbitCamera) -> Vec3 {
        let ray = camera.ray(0.0, 0.0);
        let front = self.seen().closest_on_ray(camera.eye(), ray);
        // On to the far side, or not at all if this is beside the creature.
        let (_, radius) = self.flesh().bounding_sphere();
        let mut deep = 0.0;
        for _ in 0..256 {
            let distance = self.flesh().distance(front + ray * (deep + 1e-3 * radius));
            if distance.value > 0.0 || deep > 2.0 * radius {
                break;
            }
            deep += distance.step().abs().max(1e-3 * radius);
        }
        let height = 2.0 * OrbitCamera::HALF_HEIGHT * (front - camera.eye()).dot(ray);
        front + ray * (0.5 * deep.min(height))
    }

    /// Lets go of what was selected last, except for a joint.
    pub fn deselect(&mut self) {
        self.group.clear();
        self.picked = None;
        self.picked_strap = None;
    }

    /// What the plate or strung muscle that was selected last is called.
    pub fn selected_part(&self) -> Option<&Arc<str>> {
        let strap = || self.picked_strap().map(|strap| &strap.name);
        self.picked().or_else(strap)
    }

    /// Lets go of what was selected alone, and not of several parts.
    pub fn deselect_alone(&mut self) {
        self.picked = None;
        self.picked_strap = None;
    }

    /// Lets go of the plate only.
    pub fn deselect_plate(&mut self) {
        self.picked = None;
    }

    /// The part of the gizmo that is being dragged, as it is called now.
    pub fn grip_in_hand(&self) -> Option<Grip> {
        self.in_hand.get::<SelectGrab>()?.grip
    }

    fn picked_pattern(&self) -> Option<(&Plate, &PosedPlate, Pattern)> {
        let plate = self.picked_plate()?;
        let posed = self.flesh().plate(&plate.name)?;
        let pattern = Pattern::of(&self.armature, self.flesh(), plate)?;
        Some((plate, posed, pattern))
    }

    /// The gizmo of the selected plate. `None` if that is on the far side.
    pub fn gizmo(&self, camera: &OrbitCamera) -> Option<Gizmo> {
        let (_, posed, pattern) = self.picked_pattern()?;
        let origin = posed.origin;
        let middle = camera.locate(origin);
        let long = ARROW * height_at(camera, origin);
        // It starts on the plate, wherever that is above or under the skin.
        let lift = origin - self.flesh().in_pose(pattern.middle());
        let over_skin = |way: Vec3| {
            let path = pattern.path(self.flesh(), way * long, BENDS);
            let points = path.iter().map(|p| self.flesh().in_pose(*p) + lift);
            points.map(|p| camera.locate(p)).collect()
        };
        let [along, around] = pattern.ways(self.flesh());
        let out = minus(camera.locate(origin + posed.out() * long), middle);
        // Seen from straight above it would only be a dot.
        let out = if length(out) < FLATTEST * ARROW {
            [ARROW * FRAC_1_SQRT_2; 2]
        } else {
            out
        };
        let far = posed.path.iter().map(|p| {
            let corner = posed.outside(posed.on_sheet(*p));
            length(minus(camera.locate(corner), middle))
        });
        let ring = (ROOM * far.fold(0.0, f32::max)).clamp(RING, WIDEST);
        let side = ring * FRAC_1_SQRT_2;
        Some(Gizmo {
            middle,
            arrows: vec![
                (Grip::Along, over_skin(along)),
                (Grip::Around, over_skin(around)),
                (Grip::Out, vec![middle, plus(middle, out)]),
            ],
            ring: Some(ring),
            knob: plus(middle, [side, -side]),
            aim: None,
            dots: Vec::new(),
        })
    }

    /// The corners of the selected plate that can be seen, and the places between them
    /// for new ones. `reach` is how big a dot is.
    pub fn corner_dots(&self, camera: &OrbitCamera, reach: f32) -> Vec<CornerDot> {
        let Some(plate) = self.picked_plate() else {
            return Vec::new();
        };
        let Some(posed) = self.flesh().plate(&plate.name) else {
            return Vec::new();
        };
        let sharp = &plate.sharp;
        let eye = camera.eye();
        let [corners, between] = posed.corners();
        let is_seen = |p: Vec3| {
            let hit = self.seen().raycast(eye, (p - eye).normalize());
            hit.is_none_or(|hit| eye.distance(hit) + FEEL * posed.thickness > eye.distance(p))
        };
        let in_hand = self
            .in_hand
            .get::<SelectGrab>()
            .map(|grab| (&grab.work, grab));
        if let Some((work, grab)) = in_hand
            && !matches!(work, Work::Corner { .. } | Work::Hole { .. })
            && grab.has_moved
        {
            return Vec::new();
        }
        let ends: Vec<_> = corners.iter().map(|p| camera.locate(*p)).collect();
        let mut dots = Vec::new();
        for (i, p) in between.iter().enumerate() {
            let [_, next] = beside(plate, i);
            let next = ends[next];
            // With no room it would only be in the way.
            if !self.in_hand.has::<SelectGrab>()
                && length(minus(next, ends[i])) > 3.0 * reach
                && is_seen(*p)
            {
                dots.push(CornerDot {
                    grip: Grip::Between(i),
                    at: camera.locate(*p),
                    is_doomed: false,
                    is_sharp: false,
                });
            }
        }
        for (i, p) in corners.iter().enumerate().filter(|(_, p)| is_seen(**p)) {
            dots.push(CornerDot {
                grip: Grip::Corner(i),
                at: camera.locate(*p),
                is_doomed: false,
                is_sharp: sharp.contains(&i),
            });
        }
        if let Some((_, grab)) = in_hand
            && let Some(at) = grab.doomed
        {
            dots.push(CornerDot {
                grip: Grip::Corner(usize::MAX),
                at,
                is_doomed: true,
                is_sharp: false,
            });
        }
        dots
    }

    /// The corner dot at a point of the image.
    pub fn corner_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<Grip> {
        let dots = self.corner_dots(camera, reach);
        let near = dots.iter().filter_map(|dot| {
            let gap = length(minus(dot.at, at));
            // A real corner comes before a place for one.
            let rank = matches!(dot.grip, Grip::Between(_));
            (gap < reach).then_some((rank, gap, dot.grip))
        });
        let nearest = near.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        nearest.map(|(_, _, grip)| grip)
    }

    /// The part of the gizmo at a point of the image, or the corner dot.
    pub fn grip_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<Grip> {
        let gizmo = self.gizmo(camera);
        // The tip of an arrow comes before a corner that happens to be there.
        let end = gizmo.as_ref().and_then(|gizmo| gizmo.end_near(at, reach));
        end.or_else(|| self.corner_near(camera, at, reach))
            .or_else(|| gizmo?.grip_near(at, reach))
            .or_else(|| self.hole_near(camera, at).map(Grip::Hole))
    }

    /// The hole of the selected plate that a point of the image is in.
    pub fn hole_near(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<usize> {
        let plate = self.picked_plate()?;
        let posed = self.flesh().plate(&plate.name)?;
        // From behind there is only the body to see.
        if posed.holes.is_empty() || posed.out().dot(camera.eye() - posed.origin) < 0.0 {
            return None;
        }
        let ends = posed.holes.iter().skip(1).copied();
        let holes = posed.holes.iter().zip(ends.chain([posed.path.len()]));
        let is_in = |(start, end): (&usize, usize)| {
            let edge = &posed.path[*start..end];
            let edge = edge.iter().map(|p| posed.outside(posed.on_sheet(*p)));
            let edge: Vec<_> = edge.map(|p| minus(camera.locate(p), at)).collect();
            let sides = edge.iter().zip(edge.iter().cycle().skip(1));
            let crossed = sides.filter(|(a, b)| {
                (a[1] > 0.0) != (b[1] > 0.0) && a[0] - a[1] * (b[0] - a[0]) / (b[1] - a[1]) > 0.0
            });
            crossed.count() % 2 == 1
        };
        holes.into_iter().position(is_in)
    }

    /// Makes a hole in the selected plate, if that is what is at a point of the image.
    pub fn punch_hole(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let Some((name, hit)) = self.plate_hit(camera, at) else {
            return false;
        };
        if self.picked() != Some(&name) {
            return false;
        }
        let Some(at) = self.flesh().plate(&name).map(|plate| plate.inside(hit)) else {
            return false;
        };
        self.reshape(|pattern| pattern.punch(at))
    }

    /// Fills in a hole of the selected plate.
    pub fn close_hole(&mut self, hole: usize) -> bool {
        self.reshape(|pattern| pattern.close_hole(hole))
    }

    /// Takes hold of a corner of the plate selected last. Returns false if there is none
    /// here.
    pub fn corner_press(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        let grip = self.corner_near(camera, at, reach);
        grip.is_some_and(|grip| self.take(camera, at, reach, Some(grip)))
    }

    /// Takes hold of the gizmo, or selects the plate that is here and takes hold of that.
    /// Returns false if there is none.
    pub fn select_press(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        let grip = self.grip_near(camera, at, reach);
        if grip.is_none() {
            let Some(name) = self.plate_near(camera, at) else {
                return false;
            };
            self.picked = Some(name);
        }
        self.picked_strap = None;
        self.take(camera, at, reach, grip)
    }

    fn take(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32, grip: Option<Grip>) -> bool {
        let gizmo = self.gizmo(camera);
        let Some((plate, posed, pattern)) = self.picked_pattern() else {
            return false;
        };
        let pull = |grip: Grip| {
            let arrows = gizmo.iter().flat_map(|gizmo| &gizmo.arrows);
            let line = arrows.filter(|(other, _)| *other == grip);
            line.map(|(_, line)| pull_along(camera, posed.origin, line))
                .next()
                .unwrap_or_default()
        };
        let middle = camera.locate(posed.origin);
        let [along, around] = pattern.ways(self.flesh());
        let mut held = self.flesh().in_pose(pattern.middle());
        let work = match grip {
            None | Some(Grip::Aim | Grip::Thick | Grip::Hook | Grip::Middle | Grip::End(_)) => {
                Work::Slide
            }
            Some(Grip::Along) => Work::Walk {
                way: along,
                pull: pull(Grip::Along),
            },
            Some(Grip::Around) => Work::Walk {
                way: around,
                pull: pull(Grip::Around),
            },
            Some(Grip::Out) => Work::Push {
                depth: plate.depth,
                pull: pull(Grip::Out),
            },
            Some(Grip::Turn) => Work::Turn {
                pull: pull_around(middle, at),
                side: side_seen(self.flesh(), &pattern, camera),
            },
            Some(Grip::Size) => Work::Size,
            Some(Grip::Corner(index) | Grip::Between(index)) => {
                let is_new = matches!(grip, Some(Grip::Between(_)));
                let [corners, between] = posed.corners();
                let [last, next] = beside(plate, index);
                let last = if is_new { index } else { last };
                held = if is_new {
                    let place = self.flesh().at_rest(between[index]);
                    self.flesh().in_pose(place)
                } else {
                    let corner = pattern.corner(self.flesh(), index).unwrap_or_default();
                    self.flesh().in_pose(corner)
                };
                Work::Corner {
                    index: index + usize::from(is_new),
                    is_new,
                    neighbors: [last, next].map(|i| camera.locate(corners[i])),
                    across: if index < plate.rim().len() && !plate.is_rod {
                        let rest =
                            (0..plate.rim().len()).filter(|i| ![last, index, next].contains(i));
                        rest.map(|i| (i, camera.locate(corners[i]))).collect()
                    } else {
                        Vec::new()
                    },
                    reach,
                }
            }
            Some(Grip::Hole(index)) => Work::Hole {
                index,
                from: on_plane(posed, camera, at),
            },
        };
        self.take_hold(SelectGrab {
            name: plate.name.clone(),
            work,
            skin: self.flesh().bare(),
            from: at,
            hold: minus(camera.locate(held), at),
            has_moved: false,
            // A new corner counts as one from the start.
            grip: match grip {
                Some(Grip::Between(index)) => Some(Grip::Corner(index + 1)),
                grip => grip,
            },
            doomed: None,
            halves: None,
            pattern,
            before: self.body(),
        });
        true
    }

    /// Moves what [`select_press`](Self::select_press) took hold of.
    pub fn select_drag(&mut self, camera: &OrbitCamera, at: [f32; 2]) {
        let Some(mut grab) = self.in_hand.take::<SelectGrab>() else {
            return;
        };
        grab.has_moved |= length(minus(at, grab.from)) > SHAKE;
        if grab.has_moved
            && let Some(plate) = self.dragged(&mut grab, camera, at)
        {
            self.set_plate(&plate);
        }
        self.take_hold(grab);
    }

    /// What the plate in hand becomes with the pointer at a point of the image. `None` if
    /// there is no place for it there.
    fn dragged(&self, grab: &mut SelectGrab, camera: &OrbitCamera, at: [f32; 2]) -> Option<Plate> {
        let by = minus(at, grab.from);
        let skin = &grab.skin;
        let under_pointer = || {
            let [x, y] = plus(at, grab.hold);
            let hit = skin.raycast(camera.eye(), camera.ray(x, y))?;
            Some(skin.at_rest(hit))
        };
        let old = self.plate_named(&grab.name)?;
        let middle = || {
            let posed = self.flesh().plate(&grab.name)?;
            Some(camera.locate(posed.origin))
        };
        let mut pattern = grab.pattern.clone();
        match &mut grab.work {
            Work::Slide => {
                grab.pattern.slide_to(skin, under_pointer()?);
                pattern = grab.pattern.clone();
            }
            Work::Walk { way, pull } => pattern.walk(skin, *way * dot(by, *pull)),
            Work::Push { depth, pull } => {
                let [deepest, highest] = old.depths();
                let depth = *depth + dot(by, *pull) / old.thickness;
                return Some(Plate {
                    depth: depth.clamp(deepest, highest),
                    ..old.clone()
                });
            }
            Work::Turn { pull, side } => pattern.turn(*side * dot(by, *pull)),
            Work::Size => {
                let middle = middle()?;
                let [now, first] = [at, grab.from].map(|at| length(minus(at, middle)));
                pattern.scale((now / first.max(1e-3)).clamp(SIZES[0], SIZES[1]));
            }
            Work::Corner {
                index,
                is_new,
                neighbors,
                across,
                reach,
            } => {
                let is_on = |other: &[f32; 2]| length(minus(at, *other)) < 0.7 * *reach;
                grab.halves = None;
                if let Some((to, _)) = across.iter().find(|(_, corner)| is_on(corner)) {
                    let mut to = *to;
                    if *is_new {
                        let held = plus(grab.from, grab.hold);
                        let hit = skin.raycast(camera.eye(), camera.ray(held[0], held[1]))?;
                        pattern.add_corner(skin, *index, skin.at_rest(hit));
                        to += usize::from(to >= *index);
                    }
                    let ends = [*index, to].map(|i| pattern.corner(skin, i));
                    if let Some(halves) = pattern.split(*index, to)
                        && let [Some(from), Some(to)] = ends
                    {
                        let [one, other] = halves.map(|half| self.seated(&half));
                        let ends = [from, to].map(|end| skin.in_pose(end));
                        grab.halves = Some(([one?, other?], ends));
                        grab.doomed = None;
                        pattern = grab.pattern.clone();
                        return self.reseated(old, &pattern, skin);
                    }
                }
                let is_dropped = neighbors.iter().any(is_on);
                grab.doomed = None;
                // A new corner that ends up on another one was never there.
                if is_dropped && (*is_new || pattern.can_lose_corner(*index)) {
                    grab.doomed = Some(at);
                    if !*is_new {
                        pattern.remove_corner(*index);
                    }
                } else {
                    let to = under_pointer()?;
                    if *is_new {
                        pattern.add_corner(skin, *index, to);
                    } else {
                        pattern.move_corner(skin, *index, to);
                    }
                }
                if !pattern.has_sound_holes() {
                    return None;
                }
            }
            Work::Hole { index, from } => {
                let posed = self.flesh().plate(&grab.name)?;
                pattern.move_hole(*index, on_plane(posed, camera, at) - *from);
                if !pattern.has_sound_holes() {
                    return None;
                }
            }
        }
        self.reseated(old, &pattern, skin)
    }

    /// The plate with the place and the outline of a pattern. What the pattern does not
    /// know may have changed since.
    fn reseated(&self, old: &Plate, pattern: &Pattern, skin: &Field) -> Option<Plate> {
        let laid = pattern.laid(&self.armature, skin)?;
        Some(Plate {
            home: laid.home,
            along: laid.along,
            outline: laid.outline,
            sharp: laid.sharp,
            holes: laid.holes,
            lift: laid.lift,
            ..old.clone()
        })
    }

    /// Where letting go cuts the plate in hand in two.
    pub fn cut_in_hand(&self) -> Option<[Vec3; 2]> {
        let (_, ends) = self.in_hand.get::<SelectGrab>()?.halves.as_ref()?;
        Some(*ends)
    }

    /// Lets go. The whole drag is one step to undo.
    pub fn select_release(&mut self) {
        if let Some(mut grab) = self.in_hand.take::<SelectGrab>() {
            if let Some((halves, _)) = grab.halves.take() {
                self.split_plate(grab.before, halves);
                return;
            }
            if matches!(grab.work, Work::Push { .. }) {
                self.close_skin(&grab.before, &grab.name);
            }
            self.keep_plates(grab.before);
        }
    }

    /// Takes a corner off the selected plate. Returns false if the rest would be too few,
    /// or if the creature's file inherits it.
    pub fn remove_corner(&mut self, index: usize) -> bool {
        self.reshape(|pattern| pattern.remove_corner(index))
    }

    /// Makes a corner of the selected plate a point, or smooth again.
    pub fn sharpen_corner(&mut self, index: usize) -> bool {
        self.reshape(|pattern| {
            pattern.sharpen(index);
            true
        })
    }

    /// Changes the selected plate at once, as one step to undo. Returns whether it did.
    fn reshape(&mut self, change: impl FnOnce(&mut Pattern) -> bool) -> bool {
        let Some((_, _, mut pattern)) = self.picked_pattern() else {
            return false;
        };
        if !change(&mut pattern) {
            return false;
        }
        let Some(plate) = pattern.laid(&self.armature, self.flesh()) else {
            return false;
        };
        let before = self.body();
        self.set_plate(&plate);
        let has_changed = self.armature.plates() != before.armature.plates();
        self.keep_plates(before);
        has_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clawed_arm;
    use flesh_kernel::{Armature, Bone, Joint};

    const REACH: f32 = 0.013;

    /// The demo arm with an oval on its shoulder, and the image of its middle.
    fn oval() -> (Studio, OrbitCamera, [f32; 2]) {
        let arm = clawed_arm();
        let mut studio = Studio::new(arm);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.target = Vec3::new(-0.36, 0.14, -0.03);
        camera.distance *= 0.6;
        let at = |i: usize| {
            let (sin, cos) = (i as f32 * 0.063).sin_cos();
            [0.06 * cos, 0.05 * sin]
        };
        assert!(studio.plate_draw(&camera, at(0)));
        (1..100).for_each(|i| studio.plate_drag(&camera, at(i)));
        studio.plate_release();
        let middle = studio.gizmo(&camera).unwrap().middle;
        (studio, camera, middle)
    }

    #[test]
    fn a_close_look_from_above_stays_with_what_is_on_top() {
        let mut post = Armature::new("foot", Joint::new(Vec3::ZERO, 0.1, 0.05));
        let top = Joint::new(Vec3::Y, 0.1, 0.05);
        post.grow(Armature::ROOT, "top", top, Bone::default());
        let studio = Studio::new(post);
        let middle = |shown: f32| {
            let camera = OrbitCamera {
                yaw: 0.0,
                pitch: OrbitCamera::MAX_PITCH,
                target: Vec3::Y,
                distance: 0.5 * shown / OrbitCamera::HALF_HEIGHT,
            };
            studio.framed_middle(&camera).y
        };
        assert!((middle(3.0) - 0.5).abs() < 0.05);
        assert!((0.8..1.1).contains(&middle(0.4)));
    }

    fn drag(studio: &mut Studio, camera: &OrbitCamera, from: [f32; 2], to: [f32; 2]) {
        assert!(studio.select_press(camera, from, REACH));
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            let by = minus(to, from);
            studio.select_drag(camera, [from[0] + by[0] * t, from[1] + by[1] * t]);
        }
        studio.select_release();
    }

    fn corners(studio: &Studio) -> usize {
        studio.armature.plates()[0].outline.len()
    }

    #[test]
    fn next_to_the_middle_no_arrow_is_in_the_way() {
        let (studio, camera, _) = oval();
        let gizmo = studio.gizmo(&camera).unwrap();
        for (grip, line) in &gizmo.arrows {
            let (near, far) = (shaft(line)[0], *line.last().unwrap());
            let place = |t: f32| [0, 1].map(|i| near[i] + (far[i] - near[i]) * t);
            assert_eq!(
                studio.grip_near(&camera, place(0.4), 0.2 * REACH),
                Some(*grip)
            );
            let inside = [0, 1].map(|i| gizmo.middle[i] + (near[i] - gizmo.middle[i]) * 0.6);
            assert_eq!(studio.grip_near(&camera, inside, 0.2 * REACH), None);
        }
    }

    #[test]
    fn a_click_selects_and_a_loose_drag_brings_the_plate_along() {
        let (mut studio, camera, from) = oval();
        studio.deselect();
        assert!(studio.gizmo(&camera).is_none());
        let undos = studio.changes.len();
        drag(&mut studio, &camera, from, from);
        assert!(studio.picked().is_some());
        assert_eq!(studio.changes.len(), undos, "a click changes nothing");

        let to = plus(from, [0.12, -0.03]);
        drag(&mut studio, &camera, from, to);
        let now = studio.gizmo(&camera).unwrap().middle;
        assert!(length(minus(now, to)) < 0.02, "{now:?} is not {to:?}");
        studio.undo();
        let back = studio.gizmo(&camera).unwrap().middle;
        assert!(length(minus(back, from)) < 1e-4);
    }

    #[test]
    fn every_grip_does_one_thing() {
        let (mut studio, camera, middle) = oval();
        let gizmo = studio.gizmo(&camera).unwrap();
        let first = studio.armature.plates()[0].clone();
        for (grip, line) in &gizmo.arrows {
            let tip = *line.last().unwrap();
            assert_eq!(studio.grip_near(&camera, tip, REACH), Some(*grip));
            // A new plate is all the way out already.
            let way = if *grip == Grip::Out { -1.0 } else { 1.0 };
            let by = minus(tip, middle).map(|side| side * way);
            drag(&mut studio, &camera, tip, plus(tip, by));
            let plate = studio.armature.plates()[0].clone();
            let now = studio.gizmo(&camera).unwrap().middle;
            match grip {
                Grip::Out => {
                    assert!(plate.depth < first.depth);
                    assert_eq!(plate.outline, first.outline);
                }
                _ => {
                    assert_eq!(plate.depth, first.depth);
                    let went = minus(now, middle);
                    assert!(dot(went, minus(tip, middle)) > 0.0, "{grip:?}");
                    assert!(length(went) > 0.03, "{grip:?} went {went:?}");
                }
            }
            studio.undo();
        }
        let wide = |studio: &Studio| studio.flesh.plates()[0].radius;
        let before = wide(&studio);
        let far = plus(gizmo.knob, minus(gizmo.knob, middle));
        drag(&mut studio, &camera, gizmo.knob, far);
        assert!((wide(&studio) / before - 2.0).abs() < 0.25);
        studio.undo();

        // A quarter turn on the ring.
        let start = plus(middle, [0.0, gizmo.ring.unwrap()]);
        assert_eq!(studio.grip_near(&camera, start, REACH), Some(Grip::Turn));
        drag(
            &mut studio,
            &camera,
            start,
            plus(middle, [-gizmo.ring.unwrap(), 0.0]),
        );
        assert!((wide(&studio) / before - 1.0).abs() < 0.1);
        let turned = &studio.armature.plates()[0];
        assert!(turned.outline[0].distance(first.outline[0]) > 0.01);
        assert_eq!(turned.depth, first.depth);
    }

    #[test]
    fn a_corner_can_be_a_point_and_a_plate_a_dome() {
        let (mut studio, camera, _) = oval();
        let round = studio.flesh.plates()[0].clone();
        assert!(studio.sharpen_corner(1));
        assert_eq!(studio.armature.plates()[0].sharp, [1]);
        // It stays that corner when one before it goes.
        assert!(studio.remove_corner(0));
        assert_eq!(studio.armature.plates()[0].sharp, [0]);
        assert!(
            studio
                .corner_dots(&camera, REACH)
                .iter()
                .any(|dot| dot.is_sharp)
        );
        studio.undo();
        assert!(studio.sharpen_corner(1));
        assert!(studio.armature.plates()[0].sharp.is_empty());

        let dome = studio.dials().iter().position(|dial| dial.label == "Dome");
        studio.set_dial(dome.unwrap(), 1.0);
        studio.finish_dial();
        let full = &studio.flesh.plates()[0];
        assert!((full.origin - round.origin).dot(round.out()) > 0.2 * round.radius);
        assert!(full.corners()[0][0].distance(round.corners()[0][0]) < 0.2 * round.radius);
    }

    #[test]
    fn a_hole_is_punched_moved_shaped_and_filled() {
        let (mut studio, camera, middle) = oval();
        let count = corners(&studio);
        let hard = |studio: &Studio, at: [f32; 2]| studio.plate_hit(&camera, at).is_some();
        let spot = plus(middle, [0.02, 0.0]);
        assert!(hard(&studio, spot) && studio.hole_near(&camera, spot).is_none());
        let rim = studio.flesh.plates()[0].corners()[0].clone();
        assert!(studio.punch_hole(&camera, spot));
        assert_eq!(corners(&studio), count + 6);
        assert_eq!(studio.armature.plates()[0].holes, [count]);
        assert!(!hard(&studio, spot));
        assert_eq!(studio.hole_near(&camera, spot), Some(0));
        // The rest of it stays where it is.
        let now = &studio.flesh.plates()[0].corners()[0];
        for (a, b) in rim.iter().zip(now) {
            assert!(a.distance(*b) < 1e-4);
        }
        assert!(!studio.punch_hole(&camera, spot), "there is one already");

        // Moved a bit it goes along, and at the edge of the plate it stops.
        let to = plus(middle, [-0.015, 0.0]);
        assert_eq!(studio.grip_near(&camera, spot, 0.001), Some(Grip::Hole(0)));
        assert!(studio.take(&camera, spot, REACH, Some(Grip::Hole(0))));
        studio.select_drag(&camera, to);
        studio.select_release();
        assert_eq!(studio.hole_near(&camera, to), Some(0));
        assert!(hard(&studio, plus(middle, [0.035, 0.0])));
        assert!(studio.take(&camera, to, REACH, Some(Grip::Hole(0))));
        for i in 1..40 {
            studio.select_drag(&camera, plus(to, [-0.005 * i as f32, 0.0]));
        }
        studio.select_release();
        assert!(studio.picked_pattern().unwrap().2.has_sound_holes());
        assert!(
            studio
                .hole_near(&camera, plus(middle, [-0.08, 0.0]))
                .is_none()
        );

        // The rim and the hole each keep their own corners.
        assert!(studio.sharpen_corner(count));
        assert!(studio.remove_corner(0));
        let plate = &studio.armature.plates()[0];
        assert_eq!(
            (&*plate.holes, &*plate.sharp),
            (&[count - 1][..], &[count - 1][..])
        );
        assert_eq!(beside(plate, count - 1), [count + 4, count]);
        assert_eq!(beside(plate, 0), [count - 2, 1]);
        for _ in 0..3 {
            assert!(studio.remove_corner(count - 1));
        }
        assert_eq!(corners(&studio), count + 2);
        assert!(
            studio.remove_corner(count - 1),
            "the last three go together"
        );
        assert_eq!(corners(&studio), count - 1);
        assert!(studio.armature.plates()[0].holes.is_empty());
        studio.undo();
        assert!(studio.close_hole(0));
        assert_eq!(corners(&studio), count - 1);
    }

    #[test]
    fn corners_come_move_and_go() {
        let (mut studio, camera, middle) = oval();
        let count = corners(&studio);
        let find = |studio: &Studio, grip: Grip| {
            let dots = studio.corner_dots(&camera, 0.001);
            dots.iter().find(|dot| dot.grip == grip).unwrap().at
        };
        let between = find(&studio, Grip::Between(1));
        let to = plus(between, minus(between, middle).map(|side| side * 0.5));
        assert!(studio.corner_press(&camera, between, 0.003));
        studio.select_drag(&camera, to);
        studio.select_release();
        assert_eq!(corners(&studio), count + 1);
        let new = find(&studio, Grip::Corner(2));
        assert!(length(minus(new, to)) < 0.02, "{new:?} is not {to:?}");

        // Dropped on its neighbor, it is gone.
        let neighbor = find(&studio, Grip::Corner(1));
        assert!(studio.corner_press(&camera, new, 0.003));
        studio.select_drag(&camera, neighbor);
        assert!(
            studio
                .corner_dots(&camera, REACH)
                .iter()
                .any(|d| d.is_doomed)
        );
        studio.select_release();
        assert_eq!(corners(&studio), count);

        for left in (3..count).rev() {
            assert!(studio.remove_corner(0));
            assert_eq!(corners(&studio), left);
        }
        assert!(!studio.remove_corner(0));
        (3..count).for_each(|_| studio.undo());
        assert_eq!(corners(&studio), count);
    }
}
