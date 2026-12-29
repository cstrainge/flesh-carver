//! The gizmo of several parts at once.
//!
//! The arrows move all of them the same way. The ring, the dot and the square do to each part
//! what its own gizmo would do: limbs stay where they are rooted, and plates stay on their
//! place. Only joints that are picked by themselves turn around their common middle.

use std::f32::consts::FRAC_1_SQRT_2;

use flesh_kernel::{Field, Follow, JointId, Pattern, Pose, Quat, Scar, Vec3};

use super::THICKNESS;
use super::{
    Studio,
    group::{GroupGrab, Part},
    limbs::{Lay, LimbGrab, hangs_from},
    select::{
        ARROW, FLATTEST, Gizmo, Grip, SHAKE, Wheel, dot, height_at, length, minus, plus,
        pull_along, side_seen,
    },
    whole_limb::LimbRoot,
};
use crate::OrbitCamera;

/// How big the ring is, and how far away the dot that swings limbs, in window heights.
const RING: f32 = 0.085;
const AIM: f32 = 0.17;
/// How much bigger or smaller one drag makes the parts.
const SIZES: [f32; 2] = [0.1, 10.0];
/// The arrows go up, sideways and to the front of the world, whatever is picked.
const WAYS: [(Grip, Vec3); 3] = [
    (Grip::Along, Vec3::Y),
    (Grip::Around, Vec3::X),
    (Grip::Out, Vec3::Z),
];

/// Several parts in the hand, by their gizmo.
pub(super) struct GroupGrip {
    grip: Grip,
    middle: [f32; 2],
    /// For an arrow: a unit vector, and how many meters a drag goes along it.
    way: Vec3,
    pull: [f32; 2],
    wheel: Wheel,
    /// Which way each plate and each muscle turns to follow the pointer.
    sides: [Vec<f32>; 2],
    axes: [Vec3; 3],
    /// How the limbs point on the whole.
    aim: Vec3,
    reach: f32,
    limbs: Vec<(LimbGrab, LimbRoot)>,
    /// The joints that are picked by themselves, where they are, and how thick.
    joints: Vec<(JointId, Vec3, f32)>,
    pub(super) pose: Pose,
    pub(super) strokes: Vec<Vec<Scar>>,
}

impl GroupGrip {
    fn center(&self) -> Vec3 {
        self.joints.iter().map(|(_, at, _)| at).sum::<Vec3>() / self.joints.len().max(1) as f32
    }
}

impl Studio {
    /// The limbs that are picked whole. Those that hang on another one come along with it.
    fn led_limbs(&self) -> Vec<JointId> {
        let leaders = self.leaders(None);
        let names = leaders.iter().filter_map(|part| match part {
            Part::Limb(name) => Some(&**name),
            _ => None,
        });
        let names: Vec<&str> = names.collect();
        let is_led = |name: &str| {
            let mut others = names.iter().filter(|other| **other != name);
            others.any(|other| hangs_from(&self.armature, name, other))
        };
        let own = names.iter().filter(|name| !is_led(name));
        own.filter_map(|name| self.armature.find(name)).collect()
    }

    /// The joints that are picked by themselves, without those on a limb that is.
    fn led_joints(&self) -> Vec<(JointId, Vec3, f32)> {
        let limbs = self.led_limbs();
        let is_on_limb = |name: &str| {
            let mut limbs = limbs.iter().map(|limb| self.armature.name(*limb));
            limbs.any(|limb| hangs_from(&self.armature, name, limb))
        };
        let leaders = self.leaders(None);
        let mut joints: Vec<_> = leaders
            .iter()
            .filter_map(|part| match part {
                Part::Joint(name) if !is_on_limb(name) => {
                    let handle = &self.handles[self.handle_named(name)?];
                    let radius = self.armature.joint_at_rest(handle.joint).radius;
                    Some((handle.joint, handle.position, radius))
                }
                _ => None,
            })
            .collect();
        // What others hang from goes first.
        joints.sort_by_key(|(joint, ..)| self.depth_of(*joint));
        joints
    }

    /// The gizmo of everything that is picked, if that is more than one part.
    pub fn group_gizmo(&self, camera: &OrbitCamera) -> Option<Gizmo> {
        self.document.as_ref()?;
        let leaders = self.leaders(None);
        let middles: Vec<Vec3> = leaders
            .iter()
            .filter_map(|part| match part {
                Part::Plate(name) => Some(self.flesh.plate(name)?.origin),
                Part::Joint(name) => Some(self.handles[self.handle_named(name)?].position),
                Part::Strap(name) => {
                    let line = self.strap_line(name);
                    line.get(line.len() / 2).copied()
                }
                Part::Limb(name) => {
                    let line = self.limb_line(self.armature.find(name)?);
                    let count = line.len() as f32;
                    (count > 0.0).then(|| line.iter().map(|(_, at)| at).sum::<Vec3>() / count)
                }
            })
            .collect();
        if middles.is_empty() {
            return None;
        }
        let at = middles.iter().sum::<Vec3>() / middles.len() as f32;
        let middle = camera.locate(at);
        let toward = |way: Vec3, far: f32| {
            let end = camera.locate(at + way * far * height_at(camera, at));
            let to = minus(end, middle);
            // Seen from the end it would only be a dot.
            if length(to) < FLATTEST * far {
                [-far * FRAC_1_SQRT_2; 2]
            } else {
                to
            }
        };
        let arrows = WAYS.map(|(grip, way)| {
            let tip = plus(middle, toward(way, ARROW));
            (grip, vec![middle, tip])
        });
        let is_limb = |part: &Part| matches!(part, Part::Limb(_));
        let turns = leaders.len() > 1 || !matches!(leaders[0], Part::Joint(_));
        let aim = leaders.iter().all(is_limb).then(|| self.common_aim());
        let side = RING * FRAC_1_SQRT_2;
        // The square goes where nothing else ends.
        let ends = arrows.iter().filter_map(|(_, line)| line.last().copied());
        let aim = aim.map(|aim| plus(middle, toward(aim, AIM)));
        let ends: Vec<_> = ends.chain(aim).map(|end| minus(end, middle)).collect();
        let room = |corner: &[f32; 2]| {
            let near = ends
                .iter()
                .map(|end| dot(*end, *corner) / length(*end).max(1e-6));
            near.fold(f32::NEG_INFINITY, f32::max)
        };
        let corners = [[side, -side], [side, side], [-side, side], [-side, -side]];
        let knob = corners
            .into_iter()
            .min_by(|a, b| room(a).total_cmp(&room(b)))
            .unwrap_or(corners[0]);
        Some(Gizmo {
            middle,
            arrows: arrows.to_vec(),
            ring: turns.then_some(RING),
            knob: plus(middle, knob),
            aim,
            dots: Vec::new(),
        })
    }

    /// Where the picked limbs point on the whole.
    fn common_aim(&self) -> Vec3 {
        let aims = self.led_limbs().into_iter().filter_map(|limb| {
            let line = self.limb_line(limb);
            Some((line.last()?.1 - line.first()?.1).normalize_or_zero())
        });
        aims.sum::<Vec3>().normalize_or(Vec3::Y)
    }

    pub fn group_grip_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<Grip> {
        self.group_gizmo(camera)?.grip_near(at, reach)
    }

    /// Takes hold of all picked parts by their gizmo. Returns false if it is not here.
    pub fn group_grip_press(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        let Some(gizmo) = self.group_gizmo(camera) else {
            return false;
        };
        let Some(grip) = gizmo.grip_near(at, reach) else {
            return false;
        };
        let start = self.held_middle().unwrap_or_default();
        let line = gizmo.arrows.iter().find(|(other, _)| *other == grip);
        let way = WAYS.iter().find(|(other, _)| *other == grip);
        let limbs = if matches!(grip, Grip::Turn | Grip::Aim | Grip::Size) {
            let limbs = self.led_limbs().into_iter();
            limbs
                .filter_map(|limb| Some((self.hold_limb(limb, at)?, self.limb_root(limb)?)))
                .collect()
        } else {
            Vec::new()
        };
        let mut grab = self.hold_group(camera, at, None, start);
        let side = |skin: &Field, pattern: &Pattern| side_seen(skin, pattern, camera);
        let plates = grab.plates.iter().map(|plate| side(&grab.skin, &plate.1));
        let under = grab.under_muscles.as_ref().unwrap_or(&grab.skin);
        let muscles = grab.muscles.iter();
        let sides = [
            plates.collect(),
            muscles.map(|muscle| side(under, &muscle.pattern)).collect(),
        ];
        grab.grip = Some(GroupGrip {
            wheel: Wheel::new(gizmo.middle, at),
            sides,
            grip,
            middle: gizmo.middle,
            way: way.map_or(Vec3::ZERO, |(_, way)| *way),
            pull: match (grip, line) {
                (Grip::Turn, _) => [0.0; 2],
                (_, Some((_, line))) => pull_along(camera, start, line),
                _ => [0.0; 2],
            },
            axes: camera.axes(),
            aim: self.common_aim(),
            reach: AIM,
            limbs,
            joints: self.led_joints(),
            pose: self.pose.clone(),
            strokes: self.strokes.clone(),
        });
        self.take_hold(grab);
        true
    }

    /// The part of the group's gizmo that is in hand.
    pub fn group_grip_in_hand(&self) -> Option<Grip> {
        let grab = self.in_hand.get::<GroupGrab>()?;
        grab.grip.as_ref().map(|held| held.grip)
    }

    pub(super) fn group_grip_drag(
        &mut self,
        grab: &mut GroupGrab,
        mut held: GroupGrip,
        at: [f32; 2],
        follow: Follow,
    ) -> GroupGrip {
        let by = minus(at, grab.from);
        grab.has_moved |= length(by) > SHAKE;
        if grab.has_moved {
            // The patterns start over from where they were.
            let patterns: Vec<_> = grab.plates.iter().map(|plate| plate.1.clone()).collect();
            let muscle_patterns: Vec<_> = grab
                .muscles
                .iter()
                .map(|muscle| muscle.pattern.clone())
                .collect();
            let far = match held.grip {
                Grip::Turn => held.wheel.follow(at),
                _ => dot(by, held.pull),
            };
            match held.grip {
                Grip::Turn | Grip::Aim | Grip::Size => {
                    let [now, first] = [at, grab.from].map(|at| length(minus(at, held.middle)));
                    let size = (now / first.max(1e-3)).clamp(SIZES[0], SIZES[1]);
                    for ((_, pattern, _), side) in grab.plates.iter_mut().zip(&held.sides[0]) {
                        match held.grip {
                            Grip::Turn => pattern.turn(side * far),
                            Grip::Size => pattern.scale(size),
                            _ => {}
                        }
                    }
                    for (muscle, side) in grab.muscles.iter_mut().zip(&held.sides[1]) {
                        match held.grip {
                            Grip::Turn => muscle.pattern.turn(side * far),
                            Grip::Size => {
                                muscle.pattern.scale(size);
                                muscle.factor = size;
                            }
                            _ => {}
                        }
                    }
                    self.turn_or_size(&mut held, &grab.before.armature, by, far, size, follow);
                    self.lay_group(grab, true);
                }
                _ => {
                    let by = held.way * far;
                    let goals = self.carried_by(grab, by, follow);
                    self.move_joints(grab, &goals, follow);
                    // The arrow points in the pose, and the pattern lies on the body at rest.
                    let walk = |pattern: &mut Pattern, skin: &Field| {
                        let from = skin.in_pose(pattern.middle());
                        let ahead = skin.at_rest(from + 1e-3 * held.way);
                        let way = (ahead - pattern.middle()).normalize_or_zero();
                        pattern.walk(skin, way * far);
                    };
                    for (_, pattern, _) in &mut grab.plates {
                        walk(pattern, &grab.skin);
                    }
                    if let Some(skin) = &grab.under_muscles {
                        for muscle in &mut grab.muscles {
                            walk(&mut muscle.pattern, skin);
                        }
                    }
                    self.lay_group(grab, !goals.is_empty());
                }
            }
            for (plate, pattern) in grab.plates.iter_mut().zip(patterns) {
                plate.1 = pattern;
            }
            for (muscle, pattern) in grab.muscles.iter_mut().zip(muscle_patterns) {
                muscle.pattern = pattern;
            }
        }
        held
    }

    fn turn_or_size(
        &mut self,
        held: &mut GroupGrip,
        before: &flesh_kernel::Armature,
        by: [f32; 2],
        far: f32,
        size: f32,
        follow: Follow,
    ) {
        let [right, up, forward] = held.axes;
        let swing = {
            // As if the dot were in the hand, with its way in the plane of the image.
            let to = held.aim + (right * by[0] + up * by[1]) / held.reach;
            Quat::from_rotation_arc(held.aim, to.normalize_or(held.aim))
        };
        if let Some(document) = &mut self.document {
            document.start_over();
        }
        let mut turns = Vec::new();
        for (grab, root) in &mut held.limbs {
            let in_pose = match held.grip {
                Grip::Aim => swing,
                // Each turns the way that the pointer goes around.
                Grip::Turn if root.aim.dot(forward) < 0.0 => Quat::from_axis_angle(root.aim, far),
                Grip::Turn => Quat::from_axis_angle(root.aim, -far),
                _ => Quat::IDENTITY,
            };
            let (size, shift) = match (held.grip, grab.seat) {
                (Grip::Size, Some(seat)) => seat.sized(&grab.skin, size),
                (Grip::Size, None) => (size, Vec3::ZERO),
                _ => (1.0, Vec3::ZERO),
            };
            let lay = Lay {
                at: grab.start,
                lift: 0.0,
                turn: (root.turn.inverse() * in_pose * root.turn).normalize(),
                size,
                length: 1.0,
                shift,
            };
            let lay = self.fitted(grab, lay);
            if self.lay_in_file(grab, lay, true) {
                turns.push((grab.limb.clone(), grab.lay.turn));
            }
        }
        let Some(document) = &mut self.document else {
            return;
        };
        let mirror = self.mirror;
        let Some(mut armature) = document.build().armature else {
            return;
        };
        if held.grip == Grip::Turn {
            let center = held.center();
            let turn = Quat::from_axis_angle(forward, -far);
            for (joint, at, _) in &held.joints {
                let to = center + turn * (*at - center);
                let moved = document.also(|document| {
                    let body = (&armature, &held.pose);
                    super::stretch_file(document, body, (*joint, to), None, follow, mirror)
                });
                armature = moved.unwrap_or(armature);
            }
        }
        if held.grip == Grip::Size && !held.joints.is_empty() {
            let [thin, thick] = THICKNESS;
            let old = armature.clone();
            for (joint, _, radius) in &held.joints {
                let radius = (radius * size).clamp(thin, thick);
                let name = before.name(*joint);
                let twin = before.twin(name).filter(|_| mirror);
                for name in [Some(name.into()), twin].into_iter().flatten() {
                    document.also(|document| document.set_radius(&name, radius));
                }
            }
            armature = document.build().armature.unwrap_or(armature);
            // What grows from their sides stays on them.
            let seats = armature.reseated(&old);
            for (joint, to) in &seats {
                let name = armature.name(*joint);
                document.also(|document| document.drag(name, *to, true));
            }
            if !seats.is_empty() {
                armature = document.build().armature.unwrap_or(armature);
            }
        }
        let turns: Vec<_> = turns.iter().map(|(limb, turn)| (&**limb, *turn)).collect();
        self.pose = self.turned_pose(before, &held.pose, &armature, &turns);
        self.armature = armature;
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use flesh_creature::Document;

    use super::*;

    const HAND: &str = "creature hand { anatomy {
        bone palm {
            points = [(0, 0, 0), (0, 0.4, 0)]
            radius = 0.15
        }
        bone thumb {
            parent = palm.points[0.9]
            points = [(0.2, 0, 0), (0.4, 0, 0), (0.6, 0, 0)]
            radius = 0.03
        }
        bone finger {
            parent = palm.points[0.2]
            points = [(0.2, 0, 0), (0.4, 0, 0), (0.6, 0, 0)]
            radius = 0.03
        }
    } }";

    fn hand(name: &str) -> (Studio, OrbitCamera) {
        let file = format!("flesh-group-gizmo-{name}-{}.flesh", std::process::id());
        let path = std::env::temp_dir().join(file);
        fs::write(&path, HAND).unwrap();
        let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        fs::remove_file(&path).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera)
    }

    fn place(studio: &Studio, name: &str) -> Vec3 {
        studio.handles[studio.handle_named(name).unwrap()].position
    }

    fn radius(studio: &Studio, name: &str) -> f32 {
        let joint = studio.armature.find(name).unwrap();
        studio.armature.joint_at_rest(joint).radius
    }

    fn end(gizmo: &Gizmo, grip: Grip) -> [f32; 2] {
        let mut ends = gizmo.ends().chain(gizmo.aim.map(|at| (Grip::Aim, at)));
        ends.find(|(other, _)| *other == grip).unwrap().1
    }

    /// Drags a part of the gizmo in small steps from one place to another.
    fn drag(studio: &mut Studio, camera: &OrbitCamera, path: &[[f32; 2]], grip: Grip) {
        assert!(studio.group_grip_press(camera, path[0], 0.012));
        assert_eq!(studio.group_grip_in_hand(), Some(grip));
        for at in &path[1..] {
            studio.group_drag(camera, *at, Follow::Limb);
        }
        assert_eq!(studio.group_release(), None);
        assert_eq!(studio.group_grip_in_hand(), None);
    }

    const NAMES: [&str; 6] = [
        "thumb.0", "thumb.1", "thumb.2", "finger.0", "finger.1", "finger.2",
    ];

    fn check_undo(studio: &mut Studio, before: &str) {
        assert!(studio.can_undo());
        studio.undo();
        assert_eq!(studio.document.as_ref().unwrap().text(), before);
        assert!(!studio.can_undo());
    }

    fn limbs() -> Vec<Part> {
        ["thumb.0", "finger.0"]
            .map(|name| Part::Limb(name.into()))
            .into()
    }

    #[test]
    fn an_arrow_moves_all_parts_one_way_only() {
        let (mut studio, camera) = hand("arrow");
        let text = studio.document.as_ref().unwrap().text();
        studio.group = ["thumb.1", "finger.1"]
            .map(|name| Part::Joint(name.into()))
            .into();
        let before = NAMES.map(|name| place(&studio, name));
        let gizmo = studio.group_gizmo(&camera).unwrap();
        let tip = end(&gizmo, Grip::Along);
        // The pointer strays to the side, and the parts don't.
        drag(
            &mut studio,
            &camera,
            &[tip, plus(tip, [0.02, 0.03]), plus(tip, [0.04, 0.06])],
            Grip::Along,
        );
        let by = place(&studio, "thumb.1") - before[1];
        assert!(
            by.y > 0.01 && by.x.abs() < 1e-3 && by.z.abs() < 1e-3,
            "{by}"
        );
        for i in [2, 4, 5] {
            assert!((place(&studio, NAMES[i]) - before[i]).distance(by) < 2e-3);
        }
        for i in [0, 3] {
            assert!(place(&studio, NAMES[i]).distance(before[i]) < 1e-4);
        }
        check_undo(&mut studio, &text);
    }

    #[test]
    fn limbs_grow_and_swing_from_their_own_roots() {
        let (mut studio, camera) = hand("limbs");
        let text = studio.document.as_ref().unwrap().text();
        studio.group = limbs();
        let before = NAMES.map(|name| place(&studio, name));
        let gizmo = studio.group_gizmo(&camera).unwrap();
        let out = minus(gizmo.knob, gizmo.middle);
        let far = plus(gizmo.middle, out.map(|x| 1.5 * x));
        drag(&mut studio, &camera, &[gizmo.knob, far], Grip::Size);
        for i in [0, 3] {
            let long = before[i + 1].distance(before[i + 2]);
            let now = place(&studio, NAMES[i + 1]).distance(place(&studio, NAMES[i + 2]));
            assert!((now / long - 1.5).abs() < 0.01, "{now} {long}");
            assert!((radius(&studio, NAMES[i + 2]) - 0.045).abs() < 1e-3);
            assert!(place(&studio, NAMES[i]).distance(before[i]) < 0.03);
        }
        check_undo(&mut studio, &text);

        // Both swing up by the same angle.
        let gizmo = studio.group_gizmo(&camera).unwrap();
        let aim = gizmo.aim.unwrap();
        let up = [plus(aim, [0.0, 0.05]), plus(aim, [0.0, 0.1])];
        drag(&mut studio, &camera, &[aim, up[0], up[1]], Grip::Aim);
        let ways = [0, 3].map(|i| place(&studio, NAMES[i + 2]) - place(&studio, NAMES[i]));
        let angles = ways.map(|way| way.y.atan2(way.x));
        assert!(
            angles[0] > 0.3 && (angles[0] - angles[1]).abs() < 0.01,
            "{angles:?}"
        );
        check_undo(&mut studio, &text);
    }

    #[test]
    fn joints_turn_around_their_middle_and_swell() {
        let (mut studio, camera) = hand("joints");
        let text = studio.document.as_ref().unwrap().text();
        studio.group = ["thumb.2", "finger.2"]
            .map(|name| Part::Joint(name.into()))
            .into();
        let before = [2, 5].map(|i| place(&studio, NAMES[i]));
        let gizmo = studio.group_gizmo(&camera).unwrap();
        assert!(gizmo.aim.is_none());
        // Around the ring, counterclockwise, starting where no arrow is.
        let on_ring = |angle: f32| {
            let (sin, cos) = angle.sin_cos();
            plus(gizmo.middle, [RING * cos, RING * sin])
        };
        let start = 3.6;
        drag(
            &mut studio,
            &camera,
            &[on_ring(start), on_ring(start + 0.1), on_ring(start + 0.2)],
            Grip::Turn,
        );
        let now = [2, 5].map(|i| place(&studio, NAMES[i]));
        let [old, new] = [before, now].map(|[a, b]| a - b);
        assert!((old.length() - new.length()).abs() < 2e-3);
        let turn = old.x * new.y - old.y * new.x;
        let angle = (turn / old.length_squared()).asin();
        assert!((angle - 0.2).abs() < 0.02, "{angle}");
        let middles = [before, now].map(|[a, b]| 0.5 * (a + b));
        assert!(middles[0].distance(middles[1]) < 2e-3);
        check_undo(&mut studio, &text);

        let gizmo = studio.group_gizmo(&camera).unwrap();
        let out = minus(gizmo.knob, gizmo.middle);
        let far = plus(gizmo.middle, out.map(|x| 2.0 * x));
        drag(&mut studio, &camera, &[gizmo.knob, far], Grip::Size);
        for i in [2, 5] {
            assert!((radius(&studio, NAMES[i]) - 0.06).abs() < 1e-3);
            assert!((radius(&studio, NAMES[i - 1]) - 0.03).abs() < 1e-3);
        }
        check_undo(&mut studio, &text);
    }

    #[test]
    fn the_other_side_does_the_same() {
        let (mut studio, camera) = hand("sides");
        studio.set_mirror(true);
        let copies = ["thumb.1", "finger.1"].map(|name| studio.copy_across(name).is_some());
        assert_eq!(copies, [true; 2]);
        let ours = studio
            .handles
            .iter()
            .map(|h| studio.armature.name(h.joint).to_owned());
        let ours: Vec<_> = ours.collect();
        let starts = ours.iter().filter(|name| {
            name.ends_with(".0") && !name.starts_with("palm") && place(&studio, name).x > 0.0
        });
        studio.group = starts
            .map(|name| Part::Limb(name.as_str().into()))
            .collect();
        assert_eq!(studio.group.len(), 2);
        let gizmo = studio.group_gizmo(&camera).unwrap();
        let aim = gizmo.aim.unwrap();
        drag(
            &mut studio,
            &camera,
            &[aim, plus(aim, [0.0, 0.08])],
            Grip::Aim,
        );
        for name in &ours {
            let Some(twin) = studio.other(name) else {
                continue;
            };
            let [a, b] = [&**name, &*twin].map(|name| place(&studio, name));
            assert!(a.distance(Vec3::new(-b.x, b.y, b.z)) < 2e-3, "{name}");
        }
    }

    #[test]
    fn a_click_on_the_gizmo_changes_nothing() {
        let (mut studio, camera) = hand("click");
        studio.group = limbs();
        let gizmo = studio.group_gizmo(&camera).unwrap();
        for (_, at) in gizmo.ends() {
            assert!(studio.group_grip_press(&camera, at, 0.012));
            studio.group_drag(&camera, at, Follow::Limb);
            assert_eq!(studio.group_release(), None);
        }
        assert!(!studio.can_undo());
        assert_eq!(studio.group().len(), 2);
    }

    const ARMED: &str = "creature armed { anatomy {
        bone trunk {
            points = [(0, 0, 0), (0, 0.8, 0)]
            radius = 0.15
        }
        bone arm {
            parent = trunk.points[0.9]
            points = [(0.2, 0, 0), (0.5, 0, 0), (0.8, 0, 0)]
            radius = 0.05
        }
        muscle belly {
            from = trunk.points[0.3]
            to = trunk.points[0.5]
            from_offset = (0, 0, 0.15)
            to_offset = (0, 0, 0.15)
            thickness = 0.02
        }
    } }";

    #[test]
    fn a_muscle_moves_with_whatever_it_is_picked_with() {
        let path = std::env::temp_dir().join(format!("flesh-armed-{}.flesh", std::process::id()));
        fs::write(&path, ARMED).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        fs::remove_file(&path).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let text = studio.document.as_ref().unwrap().text();
        let ends = |studio: &Studio| {
            let strap = studio.strap_named("belly").unwrap();
            studio.strap_ends(strap).unwrap()
        };
        let before = (ends(&studio), place(&studio, "arm.2"));
        // One after the other, like with Shift held.
        let last = Some(Part::Joint("arm.2".into()));
        assert_eq!(studio.toggle_muscles_too("belly", last), None);
        assert!(!studio.ungroup_muscles());
        assert_eq!(studio.group().len(), 2);

        let gizmo = studio.group_gizmo(&camera).unwrap();
        let tip = end(&gizmo, Grip::Along);
        let up = [plus(tip, [0.0, 0.02]), plus(tip, [0.0, 0.04])];
        drag(&mut studio, &camera, &[tip, up[0], up[1]], Grip::Along);
        let by = place(&studio, "arm.2") - before.1;
        assert!(by.y > 0.02, "{by}");
        for (now, old) in ends(&studio).into_iter().zip(before.0) {
            assert!((now - old).distance(by) < 0.1 * by.y, "{now} {old} {by}");
        }
        // The file says the same.
        let again = studio.document.as_ref().unwrap().build().armature.unwrap();
        assert_eq!(again.straps(), studio.armature.straps());
        check_undo(&mut studio, &text);
        assert!(ends(&studio)[0].distance(before.0[0]) < 1e-5);

        // The square makes it bigger and thicker.
        let gizmo = studio.group_gizmo(&camera).unwrap();
        let far = plus(
            gizmo.middle,
            minus(gizmo.knob, gizmo.middle).map(|x| 1.5 * x),
        );
        drag(&mut studio, &camera, &[gizmo.knob, far], Grip::Size);
        let thick = studio.strap_named("belly").unwrap().thickness;
        assert!((thick - 0.03).abs() < 1e-3, "{thick}");
        check_undo(&mut studio, &text);

        // Both go in one step.
        assert!(studio.delete_group());
        assert!(studio.strap_named("belly").is_none() && studio.armature.find("arm.2").is_none());
        check_undo(&mut studio, &text);

        // Without anything else, it is a muscle like any other.
        studio.group = vec![Part::Strap("belly".into())];
        assert!(studio.ungroup_muscles());
        assert_eq!(studio.muscles(), ["belly".into()]);
        assert!(studio.group().is_empty());
    }
}
