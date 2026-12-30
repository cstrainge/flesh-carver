//! The gizmo of a whole limb: a finger, a leg, a horn, or whatever else hangs on the body.
//!
//! It slides the limb over the skin, swings it, rolls which way it faces, and sizes it.
//! Nothing here knows what a limb is for. A finger is a thumb when it is put like one.

use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

use flesh_creature::Shape;
use flesh_kernel::{BoneLine, Field, JointId, Quat, Vec3};

use super::{
    Studio,
    limbs::{Lay, LimbGrab, seat},
    select::{ARROW, FLATTEST, Gizmo, Grip, dot, height_at, length, minus, plus, pull_around},
    solid_gizmo::SolidGrab,
};
use crate::{Dial, OrbitCamera, Tool};

/// How big the ring is, and how far away the dot that swings the limb, in window heights.
const RING: f32 = 0.085;
const AIM: f32 = 0.17;
/// In how many steps an arrow goes over the skin.
const BENDS: usize = 8;
/// How long one step over the skin is, next to an arrow.
const STEP: f32 = 0.1;
const MOST_STEPS: usize = 64;
/// How much bigger or smaller one drag makes a limb.
const SIZES: [f32; 2] = [0.1, 10.0];
/// How far the dials for length and thickness go, next to what the limb was.
const TUNED: [f32; 2] = [0.2, 3.0];
/// How short a drag can make a solid limb, in radii of its root. Any shorter is a lump.
const STUBBY: f32 = 2.0;
/// How far its tip stays out of the flesh, in radii of its root.
const TIP_OUT: f32 = 0.5;

/// Where a limb comes out of the body.
#[derive(Clone)]
pub(super) struct LimbRoot {
    limb: Arc<str>,
    /// On the skin without the limb.
    pub(super) middle: Vec3,
    /// From the resting body to the pose there.
    pub(super) turn: Quat,
    /// Over the skin: along what it is on, around that, and out. In the pose.
    ways: [Vec3; 3],
    /// Where the limb goes.
    pub(super) aim: Vec3,
    /// The body without the limb, and where on it the limb starts at rest.
    skin: Arc<Field>,
    start: Vec3,
}

impl LimbRoot {
    /// The ways of the arrows. Those over the skin come to the side that can be seen.
    fn ways_from(&self, camera: &OrbitCamera) -> [Vec3; 3] {
        let ray = (self.middle - camera.eye()).normalize();
        let [along, around, out] = self.ways;
        let seen = |way: Vec3| if way.dot(ray) > 0.2 { -way } else { way };
        [seen(along), seen(around), out]
    }
}

/// What a drag does to a limb.
#[derive(Clone)]
pub(super) enum LimbWork {
    /// It goes where the pointer is.
    Follow,
    /// It goes over the skin along an arrow, that far for a drag.
    Walk {
        way: Vec3,
        pull: [f32; 2],
    },
    Out {
        pull: [f32; 2],
    },
    /// It turns around itself. The angle is on the image, and the axis in the pose.
    Roll {
        root: LimbRoot,
        pull: [f32; 2],
        sign: f32,
    },
    /// It swings to where the pointer is.
    Aim {
        root: LimbRoot,
        reach: f32,
        axes: [Vec3; 2],
        rate: f32,
    },
    /// The tip of a solid limb goes where the pointer is. The axes are how far that is in the
    /// pose for a drag.
    Tip {
        root: LimbRoot,
        reach: Vec3,
        axes: [Vec3; 2],
    },
    Size {
        middle: [f32; 2],
    },
    /// A dial has it.
    Tune,
}

/// How many dials there are for a whole limb.
pub const WHOLE: usize = 4;

/// How long and thick a limb was when it was selected.
#[derive(Clone)]
pub(super) struct Measure {
    limb: Arc<str>,
    length: f32,
    thick: f32,
    /// Where it starts.
    start: f32,
    /// Where it ends.
    end: f32,
}

impl Studio {
    /// The first joint of the limb that a joint is on, if the limb can be moved as a whole.
    pub fn whole_limb(&self, handle: usize) -> Option<JointId> {
        let (limb, _) = self.handle_name(handle).rsplit_once('.')?;
        let first = self.armature.find(&format!("{limb}.0"))?;
        self.is_start(first).then_some(first)
    }

    pub(super) fn limb_root(&self, first: JointId) -> Option<LimbRoot> {
        let limb = self.armature.name(first);
        if let Some(root) = &*self.limb_root.borrow()
            && *root.limb == *limb
        {
            return Some(root.clone());
        }
        let skin = self.skin_without(first)?;
        let start = self.way_out(first, &skin);
        let (home, _) = seat(&self.armature, &skin, start)?;
        let part = skin.part(&home);
        let turn = part.map_or(Quat::IDENTITY, |part| {
            let [rest, posed] = [&part.rest, &part.posed].map(|bone| {
                let [side, along, _] = bone.frame();
                frame_turn(side, along)
            });
            (posed * rest.inverse()).normalize()
        });
        let normal = skin.normal_at_rest(start);
        let frame = part.map_or([Vec3::X, Vec3::Y, Vec3::Z], |part| part.rest.frame());
        let [side, along, front] = frame;
        // At the end of a bone, its length is the way out.
        let along = [along, front, side].into_iter().find_map(|way| {
            let flat = way.reject_from_normalized(normal);
            (flat.length() > 0.5).then(|| flat.normalize())
        });
        let along = along.unwrap_or(normal.any_orthonormal_vector());
        let ways = [along, along.cross(normal), normal].map(|way| turn * way);
        let middle = skin.in_pose(start);
        let line = self.limb_line(first);
        let tip = line.last().map_or(middle, |(_, tip)| *tip);
        // What is solid sits in the flesh like a tooth, and slides in and out along itself.
        let mut ways = ways;
        let mut from = middle;
        if self.is_solid_limb(first)
            && let Some((_, socket)) = line.first()
        {
            from = *socket;
            ways[2] = (tip - from).normalize_or(ways[2]);
        }
        let root = LimbRoot {
            limb: limb.into(),
            middle,
            turn,
            ways,
            aim: (tip - from).normalize_or(ways[2]),
            skin: Arc::new(skin),
            start,
        };
        *self.limb_root.borrow_mut() = Some(root.clone());
        Some(root)
    }

    /// The joints of a limb in order, and where they are.
    pub(super) fn limb_line(&self, first: JointId) -> Vec<(JointId, Vec3)> {
        let name = self.armature.name(first);
        let limb = name.strip_suffix(".0").unwrap_or(name);
        let pose = self.sway.pose(&self.armature, &self.pose);
        let places = self.armature.joints(&pose);
        let joints = (0..).map_while(|i| {
            let joint = self.armature.find(&format!("{limb}.{i}"))?;
            places.iter().find(|(other, _)| *other == joint).copied()
        });
        joints.collect()
    }

    #[cfg(test)]
    pub(crate) fn start_of(&self, first: JointId) -> Vec3 {
        self.limb_line(first)[0].1
    }

    /// Places on the bone that ends at a joint, if it is curved, without its ends.
    fn along_bone(&self, end: JointId) -> Vec<Vec3> {
        let before = self.armature.parent_of(end);
        let belly = before.filter(|before| self.armature.is_belly(*before));
        let bones = belly.into_iter().chain([end]);
        let lines = bones.filter_map(|bone| {
            let part = self.flesh().part(self.armature.name(bone))?;
            Some(part.posed.line())
        });
        let lines: Vec<_> = lines.collect();
        if lines.iter().all(BoneLine::is_straight) {
            return Vec::new();
        }
        let pieces = lines.into_iter().flat_map(BoneLine::pieces);
        let mut places: Vec<_> = pieces.map(|[_, end]| end).collect();
        places.pop();
        places
    }

    /// A line around a limb as the camera sees it, by its first joint.
    pub fn limb_outline(&self, first: JointId, camera: &OrbitCamera) -> Vec<Vec3> {
        /// How far it stays off the limb, in window heights.
        const GAP: f32 = 0.006;
        const CAP: usize = 8;
        let line = self.limb_line(first);
        let far = |joint: JointId, at: Vec3| {
            self.armature.joint_at_rest(joint).radius + GAP * height_at(camera, at)
        };
        let mut joints: Vec<(Vec3, f32)> = Vec::new();
        for (joint, at) in &line {
            let (at, wide) = (*at, far(*joint, *at));
            if let Some((_, before)) = joints.last().copied() {
                let bent = self.along_bone(*joint);
                let count = bent.len() as f32 + 1.0;
                joints.extend(bent.into_iter().enumerate().map(|(i, at)| {
                    let share = (i + 1) as f32 / count;
                    (at, before + (wide - before) * share)
                }));
            }
            joints.push((at, wide));
        }
        let [right, up, _] = camera.axes();
        // Across the bones on the image, to the left of the way they go.
        let sides: Vec<Vec3> = joints
            .windows(2)
            .map(|two| {
                let way = two[1].0 - two[0].0;
                let [x, y] = [way.dot(right), way.dot(up)];
                (up * x - right * y).normalize_or(up)
            })
            .collect();
        let (Some(first_side), Some(last_side)) = (sides.first(), sides.last()) else {
            return Vec::new();
        };
        let side = |i: usize| {
            let before = sides[i.saturating_sub(1)];
            let after = sides[i.min(sides.len() - 1)];
            (before + after).normalize_or(after)
        };
        let forward = right.cross(up);
        let cap = |(at, radius): (Vec3, f32), side: Vec3| {
            (0..=CAP).map(move |i| {
                let angle = -std::f32::consts::PI * i as f32 / CAP as f32;
                at + Quat::from_axis_angle(forward, angle) * side * radius
            })
        };
        let inner = 1..joints.len() - 1;
        let there = inner.clone().map(|i| joints[i].0 + side(i) * joints[i].1);
        let back = inner.rev().map(|i| joints[i].0 - side(i) * joints[i].1);
        let mut path: Vec<Vec3> = there
            .chain(cap(joints[joints.len() - 1], *last_side))
            .chain(back)
            .chain(cap(joints[0], -*first_side))
            .collect();
        path.extend(path.first().copied());
        path
    }

    /// The gizmo of a limb, by its first joint.
    pub fn limb_gizmo(&self, first: JointId, camera: &OrbitCamera) -> Option<Gizmo> {
        let root = self.limb_root(first)?;
        if let Some(gizmo) = self.solid_gizmo(first, &root, camera) {
            return Some(gizmo);
        }
        let at = root.middle;
        let middle = camera.locate(at);
        let long = ARROW * height_at(camera, at);
        let over_skin = |way: Vec3| -> Vec<[f32; 2]> {
            let way = root.turn.inverse() * way;
            let path = walk(&root.skin, root.start, way * long, BENDS);
            let points = path.iter().map(|p| root.skin.in_pose(*p));
            points.map(|p| camera.locate(p)).collect()
        };
        let toward = |way: Vec3, far: f32| {
            let to = minus(
                camera.locate(at + way * far * height_at(camera, at)),
                middle,
            );
            // Seen from the end it would only be a dot.
            if length(to) < FLATTEST * far {
                [far * FRAC_1_SQRT_2; 2]
            } else {
                to
            }
        };
        let [along, around, out] = root.ways_from(camera);
        let arrows = vec![
            (Grip::Along, over_skin(along)),
            (Grip::Around, over_skin(around)),
            (Grip::Out, vec![middle, plus(middle, toward(out, ARROW))]),
        ];
        let aim = plus(middle, toward(root.aim, AIM));
        // The square goes where it is not in the way of the rest.
        let side = RING * FRAC_1_SQRT_2;
        let corners = [[side, -side], [side, side], [-side, side], [-side, -side]];
        let ends = arrows.iter().filter_map(|(_, line)| line.last());
        let ends: Vec<_> = ends.chain([&aim]).map(|end| minus(*end, middle)).collect();
        let room = |corner: &[f32; 2]| {
            let near = ends
                .iter()
                .map(|end| dot(*end, *corner) / length(*end).max(1e-6));
            near.fold(f32::NEG_INFINITY, f32::max)
        };
        let knob = corners
            .into_iter()
            .min_by(|a, b| room(a).total_cmp(&room(b)))
            .unwrap_or(corners[0]);
        Some(Gizmo {
            middle,
            arrows,
            ring: Some(RING),
            knob: plus(middle, knob),
            aim: Some(aim),
            dots: Vec::new(),
        })
    }

    pub fn limb_grip_near(
        &self,
        first: JointId,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<Grip> {
        let gizmo = self.limb_gizmo(first, camera)?;
        let is_middle = length(minus(gizmo.middle, at)) < reach;
        let grip = gizmo.grip_near(at, reach);
        grip.or(is_middle.then_some(Grip::Middle))
    }

    /// Takes hold of a whole limb by its flesh, to slide it over the body.
    pub fn limb_flesh_press(&mut self, first: JointId, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        self.limb_grip = Some(Grip::Middle);
        self.limb_press_at(first, camera, at)
    }

    /// Takes hold of a limb by its gizmo. Returns false if it is not here.
    pub fn limb_grip_press(
        &mut self,
        first: JointId,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> bool {
        let grip = self.limb_grip_near(first, camera, at, reach);
        grip.is_some_and(|grip| self.limb_grip_take(first, grip, camera, at))
    }

    /// Takes hold of this part of it.
    pub(super) fn limb_grip_take(
        &mut self,
        first: JointId,
        grip: Grip,
        camera: &OrbitCamera,
        at: [f32; 2],
    ) -> bool {
        if grip == Grip::Middle {
            self.limb_grip = Some(grip);
            return self.limb_press_at(first, camera, at);
        }
        if matches!(grip, Grip::Thick | Grip::Hook) {
            self.limb_grip = Some(grip);
            return self.solid_press(first, grip, camera, at);
        }
        let (Some(root), Some(gizmo), Some(mut grab)) = (
            self.limb_root(first),
            self.limb_gizmo(first, camera),
            self.hold_limb(first, at),
        ) else {
            return false;
        };
        let middle = gizmo.middle;
        let line = gizmo.arrows.iter().find(|(other, _)| *other == grip);
        let pull = line.map_or([0.0; 2], |(_, line)| {
            super::select::pull_along(camera, root.middle, line)
        });
        let rest = |way: Vec3| root.turn.inverse() * way;
        let [right, up, forward] = camera.axes();
        grab.work = match grip {
            Grip::Along => LimbWork::Walk {
                way: rest(root.ways_from(camera)[0]),
                pull,
            },
            Grip::Around => LimbWork::Walk {
                way: rest(root.ways_from(camera)[1]),
                pull,
            },
            // The arrow of a solid one shows the way in.
            Grip::Out if grab.seat.is_some() => LimbWork::Out {
                pull: pull.map(|side| -side),
            },
            Grip::Out => LimbWork::Out { pull },
            Grip::Turn => LimbWork::Roll {
                pull: pull_around(middle, at),
                // It turns the way that the pointer goes around.
                sign: if root.aim.dot(forward) < 0.0 {
                    1.0
                } else {
                    -1.0
                },
                root,
            },
            Grip::Aim if grab.seat.is_some() => {
                let line = self.limb_line(first);
                let ends = [line.first(), line.last()].map(|end| end.map_or(root.middle, |e| e.1));
                let high = height_at(camera, ends[1]);
                LimbWork::Tip {
                    reach: ends[1] - ends[0],
                    axes: [right * high, up * high],
                    root,
                }
            }
            Grip::Aim => {
                let high = height_at(camera, root.middle);
                LimbWork::Aim {
                    reach: AIM * high,
                    axes: [right, up],
                    rate: high,
                    root,
                }
            }
            _ => LimbWork::Size { middle },
        };
        self.limb_grip = Some(grip);
        self.take_hold(grab);
        true
    }

    /// The part of a limb's gizmo that is in hand.
    pub fn limb_grip_in_hand(&self) -> Option<Grip> {
        self.limb_grip
            .filter(|_| self.in_hand.has::<LimbGrab>() || self.in_hand.has::<SolidGrab>())
    }

    /// Does what a limb's gizmo is held for.
    pub(super) fn work_limb(&mut self, grab: &mut LimbGrab, at: [f32; 2]) {
        let by = minus(at, grab.from);
        let start = grab.start;
        let still = Lay {
            at: start,
            lift: 0.0,
            turn: Quat::IDENTITY,
            size: 1.0,
            length: 1.0,
            shift: Vec3::ZERO,
        };
        let turned = |root: &LimbRoot, turn: Quat| {
            let turn = root.turn.inverse() * turn * root.turn;
            Lay {
                turn: turn.normalize(),
                ..still
            }
        };
        let lay = match &mut grab.work {
            LimbWork::Follow | LimbWork::Tune => return,
            LimbWork::Walk { way, pull } => {
                let far = *way * dot(by, *pull);
                let step = STEP * length(*pull) * ARROW;
                let steps = (far.length() / step.max(1e-6)).ceil() as usize;
                let path = walk(&grab.skin, start, far, steps.clamp(1, MOST_STEPS));
                let mut turn = Quat::IDENTITY;
                for ends in path.windows(2) {
                    let outs = [ends[0], ends[1]].map(|p| grab.skin.normal_at_rest(p));
                    turn = Quat::from_rotation_arc(outs[0], outs[1]) * turn;
                }
                let to = path.last().copied().unwrap_or(start);
                return self.walk_limb(grab, to, to, turn.normalize());
            }
            LimbWork::Out { pull } => match grab.seat {
                Some(seat) => Lay {
                    shift: seat.along(&grab.skin, dot(by, *pull)),
                    ..still
                },
                None => Lay {
                    lift: dot(by, *pull),
                    ..still
                },
            },
            LimbWork::Tip {
                root,
                reach,
                axes: [right, up],
            } => {
                let to = *reach + *right * by[0] + *up * by[1];
                let long = reach.length().max(1e-6);
                let least = grab.seat.map_or(0.0, |seat| STUBBY * seat.radius / long);
                let length = (to.length() / long).clamp(least.clamp(SIZES[0], 1.0), SIZES[1]);
                let to = to.normalize_or(root.aim);
                let lay = |share: f32| Lay {
                    length: 1.0 + (length - 1.0) * share,
                    ..turned(
                        root,
                        Quat::from_rotation_arc(
                            root.aim,
                            root.aim.lerp(to, share).normalize_or(root.aim),
                        ),
                    )
                };
                match grab.seat {
                    // It goes as far as its tip stays out of the flesh.
                    Some(seat) => {
                        let is_out = |share: f32| {
                            let lay = lay(share);
                            let tip = seat.root + lay.turn * (seat.tip - seat.root) * lay.length;
                            grab.skin.body_at_rest(tip) > TIP_OUT * seat.radius
                        };
                        let steps = 16;
                        let share = (1..=steps).map(|i| i as f32 / steps as f32);
                        lay(share
                            .take_while(|share| is_out(*share))
                            .last()
                            .unwrap_or(0.0))
                    }
                    None => lay(1.0),
                }
            }
            LimbWork::Roll { root, pull, sign } => {
                let by = dot(minus(at, grab.from), *pull);
                turned(root, Quat::from_axis_angle(root.aim, *sign * by))
            }
            LimbWork::Aim {
                root,
                reach,
                axes: [right, up],
                rate,
            } => {
                let to = root.aim * *reach + (*right * by[0] + *up * by[1]) * *rate;
                let to = to.normalize_or(root.aim);
                turned(root, Quat::from_rotation_arc(root.aim, to))
            }
            LimbWork::Size { middle } => {
                let [now, first] = [at, grab.from].map(|at| length(minus(at, *middle)));
                let size = (now / first.max(1e-3)).clamp(SIZES[0], SIZES[1]);
                let (size, shift) = grab
                    .seat
                    .map_or((size, Vec3::ZERO), |seat| seat.sized(&grab.skin, size));
                Lay {
                    size,
                    shift,
                    ..still
                }
            }
        };
        self.lay_limb(grab, lay);
    }

    /// How long a limb is, and how thick on average, at rest.
    fn measure(&self, first: JointId) -> Measure {
        let joints: Vec<_> = self.limb_line(first);
        let joints = joints.iter().map(|(i, _)| self.armature.joint_at_rest(*i));
        let joints: Vec<_> = joints.collect();
        let bones = joints.windows(2);
        Measure {
            limb: self.armature.name(first).into(),
            length: bones.map(|b| b[0].position.distance(b[1].position)).sum(),
            thick: joints.iter().map(|j| 2.0 * j.radius).sum::<f32>() / joints.len().max(1) as f32,
            start: joints.first().map_or(0.0, |j| 2.0 * j.radius),
            end: joints.last().map_or(0.0, |j| 2.0 * j.radius),
        }
    }

    /// How long and thick a limb is, in centimeters, by its first joint.
    pub fn whole_limb_dials(&self, first: JointId) -> [Dial; WHOLE] {
        let now = self.measure(first);
        let mut base = self.limb_measure.borrow_mut();
        let is_in = |now: f32, was: f32| (TUNED[0] * was..=TUNED[1] * was).contains(&now);
        let base = match &mut *base {
            Some(base)
                if base.limb == now.limb
                    && is_in(now.length, base.length * 1.001)
                    && is_in(now.thick, base.thick * 1.001)
                    && is_in(now.start, base.start * 1.001)
                    && is_in(now.end, base.end * 1.001) =>
            {
                base.clone()
            }
            base => base.insert(now.clone()).clone(),
        };
        let dial = |label: &str, value: f32, was: f32| Dial {
            label: label.to_owned(),
            value: 100.0 * value,
            range: TUNED.map(|times| 100.0 * times * was),
        };
        [
            dial("Length (cm)", now.length, base.length),
            dial("Thickness (cm)", now.thick, base.thick),
            dial("Thickness at its start (cm)", now.start, base.start),
            dial("Thickness at its tip (cm)", now.end, base.end),
        ]
    }

    /// Turns one of those. Returns false if the creature's file keeps it from changing.
    /// Finish with [`limb_release`](Self::limb_release) and
    /// [`drop_joint`](Self::drop_joint).
    pub fn set_whole_limb_dial(&mut self, first: JointId, index: usize, value: f32) -> bool {
        let value = value / 100.0;
        if index == 0 {
            if !self.in_hand.has::<LimbGrab>() {
                self.limb_length = self.measure(first).length;
                let Some(mut grab) = self.hold_limb(first, [0.0; 2]) else {
                    return false;
                };
                grab.work = LimbWork::Tune;
                self.take_hold(grab);
            }
            let Some(mut grab) = self.in_hand.take::<LimbGrab>() else {
                return false;
            };
            let lay = Lay {
                at: grab.start,
                lift: 0.0,
                turn: Quat::IDENTITY,
                size: 1.0,
                length: (value / self.limb_length.max(1e-6)).clamp(SIZES[0], SIZES[1]),
                shift: Vec3::ZERO,
            };
            self.lay_limb(&mut grab, lay);
            self.take_hold(grab);
            return true;
        }
        let joints: Vec<_> = self.limb_line(first).iter().map(|(i, _)| *i).collect();
        if self.grab.is_none() {
            let position = self.armature.joint_at_rest(first).position;
            self.grab = Some(self.hold(joints[0], Tool::Stretch, position, Vec3::Z));
        }
        let Some(before) = self.grab.as_ref().map(|grab| grab.before.armature.clone()) else {
            return false;
        };
        let radius = |joint| before.joint_at_rest(joint).radius;
        let joints = if index == 2 { &joints[..1] } else { &joints };
        let thick = joints.iter().map(|joint| 2.0 * radius(*joint)).sum::<f32>();
        let factor = value * joints.len() as f32 / thick.max(1e-6);
        // A new tip thickens or thins all of it on the way there.
        let mut far = 0.0;
        let places = joints
            .iter()
            .map(|joint| before.joint_at_rest(*joint).position);
        let places: Vec<_> = places.collect();
        let mut along = vec![0.0];
        for pair in places.windows(2) {
            far += pair[0].distance(pair[1]);
            along.push(far);
        }
        let tip = value / (2.0 * radius(joints[joints.len() - 1])).max(1e-6);
        let shapes = joints.iter().zip(along).map(|(joint, along)| {
            let factor = match index {
                3 => 1.0 + (tip - 1.0) * along / far.max(1e-6),
                _ => factor,
            };
            let shape = Shape {
                radius: radius(*joint) * factor,
                aspect: before.aspect(*joint),
            };
            (*joint, shape)
        });
        let shapes: Vec<_> = shapes.collect();
        let is_done = self.set_shapes(&before, &shapes, None);
        if let Some(grab) = self.grab.as_mut().filter(|_| is_done) {
            grab.moved = true;
        }
        is_done
    }
}

/// The turn from the world to a frame with a side and a length.
fn frame_turn(side: Vec3, along: Vec3) -> Quat {
    Quat::from_mat3(&glam::Mat3::from_cols(side, along, side.cross(along)))
}

/// The way over the resting skin from a place, straight ahead for a distance.
fn walk(skin: &Field, from: Vec3, far: Vec3, steps: usize) -> Vec<Vec3> {
    let step = far.length() / steps as f32;
    let mut way = far.normalize_or_zero();
    let mut path = vec![from];
    let (mut at, mut out) = (from, skin.normal_at_rest(from));
    for _ in 0..steps {
        way = way.reject_from_normalized(out).normalize_or_zero();
        let next = skin.settle_at_rest(at + way * step);
        let up = skin.normal_at_rest(next);
        way = Quat::from_rotation_arc(out, up) * way;
        (at, out) = (next, up);
        path.push(at);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::beating::keep;
    use crate::studio::mirror::tests::{assert_even, at, ball, clean_up, grow_arm, pull_fan};
    use flesh_creature::Document;

    const REACH: f32 = 0.013;

    fn pull(studio: &mut Studio, camera: &OrbitCamera, limb: &str, grip: Grip, by: [f32; 2]) {
        let first = studio.armature.find(&format!("{limb}.0")).unwrap();
        let gizmo = studio.limb_gizmo(first, camera).unwrap();
        let from = gizmo.place(grip).unwrap();
        assert!(studio.limb_grip_press(first, camera, from, REACH));
        assert_eq!(studio.limb_grip_in_hand(), Some(grip));
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            studio.limb_drag(camera, plus(from, by.map(|side| side * t)));
        }
        assert!(studio.limb_release());
    }

    fn tune(studio: &mut Studio, limb: &str, index: usize, times: f32) {
        let first = studio.armature.find(&format!("{limb}.0")).unwrap();
        let value = studio.whole_limb_dials(first)[index].value;
        for t in [0.3, 0.7, 1.0] {
            let to = value * (1.0 + (times - 1.0) * t);
            assert!(studio.set_whole_limb_dial(first, index, to));
        }
        studio.limb_release();
        studio.drop_joint();
        let now = studio.whole_limb_dials(first)[index].value;
        assert!((now / value - times).abs() < 0.02, "{now} from {value}");
    }

    #[test]
    fn any_finger_can_be_a_thumb() {
        let (mut studio, mut camera, path) = ball("two-thumbs");
        grow_arm(&mut studio, &camera);
        let wrist = camera.locate(at(&studio, "limb_left.2"));
        pull_fan(&mut studio, &camera, wrist, [0.2, -0.06]);
        keep(&mut studio, "hand-0");
        // Four are enough.
        studio.set_fan_dial(0, 4.0);
        assert!(studio.fan_release());
        let rays = studio.fans.last().unwrap().names.rays.clone();
        let rays: [&str; 4] = [0, 1, 2, 3].map(|i| &*rays[i]);
        // It does not matter how the hand got there.
        studio.save_as(&path).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        assert!(studio.fans.is_empty());
        camera.target = at(&studio, &format!("{}.1", rays[1]));
        camera.distance *= 0.5;
        for ray in [rays[1], rays[2]] {
            tune(&mut studio, ray, 0, 1.25);
            tune(&mut studio, ray, 1, 1.3);
        }
        for (ray, up) in [(rays[0], -1.0), (rays[3], 1.0)] {
            pull(&mut studio, &camera, ray, Grip::Middle, [-0.1, 0.02 * up]);
            let tip = |studio: &Studio| camera.locate(at(studio, &format!("{ray}.3")));
            let before = tip(&studio);
            pull(&mut studio, &camera, ray, Grip::Aim, [-0.04, 0.1 * up]);
            let went = minus(tip(&studio), before);
            assert!(went[0] < 0.0 && went[1] * up > 0.05, "{went:?}");
            tune(&mut studio, ray, 0, 0.85);
            tune(&mut studio, ray, 1, 1.25);
            keep(&mut studio, &format!("hand-{ray}"));
            // From above, where the palm is below.
            let mut above = camera;
            above.pitch = 1.5;
            pull(&mut studio, &above, ray, Grip::Aim, [0.0, -0.08]);
            pull(&mut studio, &camera, ray, Grip::Turn, [0.085, 0.085 * up]);
        }
        assert_even(&studio);
        keep(&mut studio, "hand-2");

        // Both close on the fingers, from their own side.
        let tip = |studio: &Studio, ray: &str| at(studio, &format!("{ray}.3"));
        let fingers = 0.5 * (tip(&studio, rays[1]) + tip(&studio, rays[2]));
        let palm = at(&studio, "limb_left.2").lerp(fingers, 0.55) + Vec3::Z * 0.055;
        let open = [rays[0], rays[3]].map(|ray| tip(&studio, ray).distance(palm));
        let mut side = camera;
        side.yaw = 0.5;
        for ray in [rays[0], rays[3]] {
            let handle = studio.handle_named(&format!("{ray}.3")).unwrap();
            let [from, to] = [tip(&studio, ray), palm].map(|p| side.locate(p));
            studio.grab(handle, &side, side.ray(from[0], from[1]), Tool::Pose);
            for i in 1..=10 {
                let t = i as f32 / 10.0;
                let [x, y] = plus(from, minus(to, from).map(|side| side * t));
                studio.pull(side.eye(), side.ray(x, y), flesh_kernel::Follow::Limb);
            }
            studio.drop_joint();
        }
        let closed = [rays[0], rays[3]].map(|ray| tip(&studio, ray).distance(palm));
        assert!(closed[0] < 0.4 * open[0] && closed[1] < 0.4 * open[1]);
        keep(&mut studio, "hand-3");
        clean_up(path);
    }

    #[test]
    fn every_part_of_the_gizmo_does_one_thing_and_can_be_undone() {
        let (mut studio, mut camera, path) = ball("limb-gizmo");
        grow_arm(&mut studio, &camera);
        camera.yaw = 0.4;
        let text = |studio: &Studio| studio.document.as_ref().unwrap().text();
        let before = text(&studio);
        let limb = "limb_left";
        let points = |studio: &Studio| [0, 1, 2].map(|i| at(studio, &format!("{limb}.{i}")));
        let first = studio.armature.find("limb_left.0").unwrap();
        let old = points(&studio);
        let long = |p: [Vec3; 3]| p[0].distance(p[1]) + p[1].distance(p[2]);
        let thick = |studio: &Studio| studio.measure(first).thick;
        let was_thick = thick(&studio);
        let size = |studio: &Studio, by: f32, thicker: f32| {
            assert!((long(points(studio)) / long(old) - by).abs() < 0.02);
            assert!((thick(studio) / was_thick - thicker).abs() < 0.02);
        };
        for grip in [
            Grip::Along,
            Grip::Around,
            Grip::Out,
            Grip::Middle,
            Grip::Aim,
        ] {
            let gizmo = studio.limb_gizmo(first, &camera).unwrap();
            let by = match gizmo.arrows.iter().find(|(other, _)| *other == grip) {
                Some((_, line)) => minus(line[1], line[0]).map(|x| 5.0 * x),
                None => [0.02, 0.05],
            };
            pull(&mut studio, &camera, limb, grip, by);
            assert_even(&studio);
            size(&studio, 1.0, 1.0);
            let now = points(&studio);
            let far = now[2].distance(old[2]);
            assert!(far > 5e-3, "{grip:?} {far}");
            if grip == Grip::Out {
                let ways = [0, 1, 2].map(|i| now[i] - old[i]);
                assert!(ways[0].distance(ways[2]) < 1e-3);
            }
            studio.undo();
            assert_eq!(text(&studio), before, "{grip:?}");
        }
        // Rolling turns the elbow around the line to the hand.
        let ring = studio.limb_gizmo(first, &camera).unwrap().ring.unwrap();
        pull(&mut studio, &camera, limb, Grip::Turn, [ring, ring]);
        assert_even(&studio);
        size(&studio, 1.0, 1.0);
        let now = points(&studio);
        let turned = [now[1].distance(old[1]), now[2].distance(old[2])];
        assert!(turned[0] > 3.0 * turned[1], "{turned:?}");
        studio.undo();
        let gizmo = studio.limb_gizmo(first, &camera).unwrap();
        let knob = minus(gizmo.knob, gizmo.middle);
        pull(
            &mut studio,
            &camera,
            limb,
            Grip::Size,
            knob.map(|x| 0.5 * x),
        );
        assert_even(&studio);
        size(&studio, 1.5, 1.5);
        studio.undo();
        tune(&mut studio, limb, 0, 1.4);
        size(&studio, 1.4, 1.0);
        assert_even(&studio);
        studio.undo();
        let thick = |studio: &Studio, i: usize| {
            studio.thickness(studio.handle_named(&format!("{limb}.{i}")).unwrap())
        };
        let start = thick(&studio, 0);
        tune(&mut studio, limb, 3, 0.4);
        assert!((thick(&studio, 0) - start).abs() < 1e-3 * start);
        assert_even(&studio);
        studio.undo();
        tune(&mut studio, limb, 1, 0.7);
        size(&studio, 1.0, 0.7);
        studio.undo();
        assert_eq!(text(&studio), before);
        clean_up(path);
    }
}
