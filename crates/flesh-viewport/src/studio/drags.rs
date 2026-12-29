//! What a drag with the Pose tool does: it pulls a limb, draws a line for it, stretches it or
//! cracks a joint. And the pins that hold what should stay put.

use flesh_kernel::{Armature, Field, JointId, Pose, TaperedCapsule, Vec3, mirrored};

use super::{Grab, Growth, Studio};
use crate::Tool;

/// What a drag with the Pose tool does to a limb.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Pull {
    /// Brings the joint to the pointer.
    #[default]
    Reach,
    /// Lays the limb along the way that the pointer goes, from the joint on.
    Draw,
    /// Makes the limb as long as it takes.
    Stretch,
    /// Bends the joint before it any way, past its limits too.
    Crack,
}

/// How far a drawn line goes before the next place on it, relative to how thick the limb is.
const SPACING: f32 = 0.3;
/// How long a new limb can be drawn, in its thickness.
const MOST_LONG: f32 = 150.0;
/// How far beside something the pointer has to go to be past it, relative to that.
const PAST: f32 = 0.25;
/// How steeply a line climbs over itself where it crosses.
const RISE: f32 = 0.3;
/// A body part that moves less than this while its pose changes stands still, relative to
/// the size of the body.
const PLANTED: f32 = 0.02;

/// A line that is being drawn for a limb.
#[derive(Clone)]
pub(super) struct Line {
    spots: Vec<Spot>,
    /// What the limb can lie on or wind around.
    solids: Vec<Solid>,
    /// Whether the line is on the body now, or beside it.
    is_over: bool,
    /// Whether it goes behind the body this time.
    is_behind: bool,
    /// Where it was drawn from, and where the pointer went.
    trail: Vec<(Vec3, Vec3)>,
    /// How long the line may get, and how thick the limb is along it.
    length: f32,
    radii: Vec<(f32, f32)>,
}

#[derive(Clone)]
struct Solid {
    shape: TaperedCapsule,
    /// From which place on the line it is in the way. `None` while the line, which starts in
    /// it, has not come out yet.
    since: Option<usize>,
}

#[derive(Clone, Copy)]
struct Spot {
    /// On the plane that the pointer moves in.
    at: Vec3,
    /// Away from the eye.
    ray: Vec3,
    /// How far behind the plane it is, if it lies on something.
    depth: Option<f32>,
    is_behind: bool,
    radius: f32,
}

impl Line {
    fn new(armature: &Armature, grab: &Grab, toward: Vec3) -> Self {
        let body = &grab.flesh;
        // With the bone that ends where it starts, which it can never get away from.
        let is_on_limb = |joint: JointId| {
            std::iter::successors(Some(joint), |joint| armature.parent_of(*joint))
                .any(|before| before == grab.joint)
        };
        let joints = armature.joints(&grab.pose);
        let limb = armature.limb_from(&grab.pose, grab.joint, toward);
        let place = |joint| at(&joints, joint);
        let mut length = 0.0;
        let mut radii = vec![(0.0, armature.joint_at_rest(grab.joint).radius)];
        for pair in limb.windows(2) {
            length += place(pair[0]).distance(place(pair[1]));
            radii.push((length, armature.joint_at_rest(pair[1]).radius));
        }
        Self {
            spots: vec![Spot {
                at: grab.from,
                ray: grab.facing,
                depth: Some(0.0),
                is_behind: false,
                radius: radii[0].1,
            }],
            solids: solids(body, armature, is_on_limb, grab.from),
            is_over: false,
            is_behind: false,
            trail: Vec::new(),
            length,
            radii,
        }
    }

    /// A line for a new limb, which is this thick. It can wind around anything, also around
    /// what it grows from.
    fn growing(armature: &Armature, grab: &Grab, radius: f32) -> Self {
        Self {
            spots: vec![Spot {
                at: grab.from,
                ray: grab.facing,
                depth: Some(0.0),
                is_behind: false,
                radius,
            }],
            solids: solids(&grab.flesh, armature, |_| false, grab.from),
            is_over: false,
            is_behind: false,
            trail: Vec::new(),
            length: MOST_LONG * radius,
            radii: vec![(0.0, radius)],
        }
    }

    /// The same line for a limb of another thickness.
    pub(super) fn drawn_again(&self, radius: f32) -> Self {
        let start = Spot {
            radius,
            ..self.spots[0]
        };
        let solids = self.solids.iter().map(|solid| Solid {
            shape: solid.shape.clone(),
            since: (solid.shape.distance(start.at).value > 0.0).then_some(0),
        });
        let mut line = Self {
            spots: vec![start],
            solids: solids.collect(),
            is_over: false,
            is_behind: false,
            trail: Vec::new(),
            length: MOST_LONG * radius,
            radii: vec![(0.0, radius)],
        };
        for (eye, to) in &self.trail {
            line.go(*eye, *to);
        }
        line
    }

    fn radius(&self, along: f32) -> f32 {
        let after = self.radii.partition_point(|(at, _)| *at < along);
        let Some((to, thin)) = self.radii.get(after).copied() else {
            return self.radii[self.radii.len() - 1].1;
        };
        let (from, thick) = self.radii[after.saturating_sub(1)];
        let t = ((along - from) / (to - from).max(1e-6)).clamp(0.0, 1.0);
        thick + (thin - thick) * t
    }

    /// Goes on to where the pointer is now.
    fn go(&mut self, eye: Vec3, to: Vec3) {
        self.trail.push((eye, to));
        // Measured once, or a long line would take longer with every step.
        let drawn = self.places();
        let mut long: f32 = drawn.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
        loop {
            let last = self.spots[self.spots.len() - 1];
            let radius = self.radius(long);
            let step = SPACING * radius;
            // Bones are straight, so they take a little more line than they are long.
            if last.at.distance(to) < step || long > 1.3 * self.length {
                return;
            }
            let at = last.at + (to - last.at).clamp_length_max(step);
            let Some(ray) = (at - eye).try_normalize() else {
                return;
            };
            self.add(eye, at, ray, radius);
            long += last.at.distance(at);
        }
    }

    fn add(&mut self, eye: Vec3, at: Vec3, ray: Vec3, radius: f32) {
        let far = eye.distance(at);
        for solid in &mut self.solids {
            // All the way out, or it would lie down on what it comes from.
            if solid.since.is_none() && gap(&[&solid.shape], eye, ray, 4.0 * far) > radius {
                solid.since = Some(self.spots.len());
            }
        }
        let solids = self.solids.iter().filter(|solid| solid.since.is_some());
        let solids: Vec<_> = solids.map(|solid| &solid.shape).collect();
        let away = gap(&solids, eye, ray, 4.0 * far);
        if away <= 0.0 && !self.is_over {
            self.is_over = true;
        } else if away > PAST * radius && self.is_over {
            // Coming back over it, the limb goes around the other side.
            self.is_over = false;
            self.is_behind = !self.is_behind;
        }
        let is_behind = self.is_behind != (!self.is_over && self.was_over());
        // Where a limb this thick would touch it.
        let depth = if is_behind {
            let back = eye + ray * 4.0 * far;
            touch(&solids, back, -ray, 4.0 * far, radius).map(|t| 3.0 * far - t)
        } else {
            touch(&solids, eye, ray, 4.0 * far, radius).map(|t| t - far)
        };
        self.spots.push(Spot {
            at,
            ray,
            depth,
            is_behind,
            radius,
        });
    }

    /// Whether the line has been over something since it started.
    fn was_over(&self) -> bool {
        self.spots[1..].iter().any(|spot| spot.depth.is_some())
    }

    /// The line in space.
    pub(super) fn places(&self) -> Vec<Vec3> {
        // Beside the body it goes evenly from one depth to the next.
        let mut depths: Vec<f32> = Vec::with_capacity(self.spots.len());
        let mut last = (0, 0.0);
        for (i, spot) in self.spots.iter().enumerate() {
            let Some(depth) = spot.depth else {
                depths.push(last.1);
                continue;
            };
            for (j, between) in depths.iter_mut().enumerate().skip(last.0 + 1) {
                let t = (j - last.0) as f32 / (i - last.0) as f32;
                *between = last.1 + (depth - last.1) * t;
            }
            depths.push(depth);
            last = (i, depth);
        }
        let mut places: Vec<Vec3> = Vec::with_capacity(self.spots.len());
        let mut longs: Vec<f32> = Vec::with_capacity(self.spots.len());
        for (spot, depth) in self.spots.iter().zip(depths) {
            let mut at = spot.at + spot.ray * depth;
            // Where the line crosses itself, the later part goes over the earlier one.
            for ((other, before), long) in self.spots.iter().zip(&places).zip(&longs) {
                let room = spot.radius + other.radius;
                let now = longs.last().copied().unwrap_or(0.0);
                if now - long < 2.5 * room {
                    break;
                }
                let along = (before - spot.at).dot(spot.ray);
                let aside = (spot.at + spot.ray * along).distance(*before);
                if aside < room && at.distance(*before) < room {
                    let over = (room * room - aside * aside).sqrt();
                    let over = if spot.is_behind { over } else { -over };
                    at = spot.at + spot.ray * (along + over);
                }
            }
            // The way up there starts well before, so that it winds and does not step.
            let mut after = at;
            for (place, spot) in places.iter_mut().zip(&self.spots).skip(1).rev() {
                let side = if spot.is_behind { spot.ray } else { -spot.ray };
                let up = |p: Vec3| (p - spot.at).dot(side);
                let allowed = up(after) - RISE * place.distance(after).max(1e-6);
                if up(*place) >= allowed {
                    break;
                }
                *place += side * (allowed - up(*place));
                after = *place;
            }
            let step = places.last().map_or(0.0, |last| last.distance(at));
            longs.push(longs.last().copied().unwrap_or(0.0) + step);
            places.push(at);
        }
        for _ in 0..3 {
            let before = places.clone();
            for i in 1..places.len().saturating_sub(1) {
                places[i] = 0.5 * before[i] + 0.25 * (before[i - 1] + before[i + 1]);
            }
        }
        for (i, (place, spot)) in places.iter_mut().zip(&self.spots).enumerate().skip(1) {
            for solid in &self.solids {
                if solid.since.is_some_and(|since| since <= i) {
                    *place = pushed_out(&solid.shape, *place, spot.radius);
                }
            }
        }
        places
    }
}

/// The bones that a limb can lie on: all but its own, and what grows from it.
fn solids(
    body: &Field,
    armature: &Armature,
    is_on_limb: impl Fn(JointId) -> bool,
    start: Vec3,
) -> Vec<Solid> {
    let parts = body.parts().iter().filter(|part| {
        let bone = part.name.split('/').next().unwrap_or_default();
        armature.find(bone).is_some_and(|joint| !is_on_limb(joint))
    });
    let solid = |shape: TaperedCapsule| Solid {
        since: (shape.distance(start).value > 0.0).then_some(0),
        shape,
    };
    parts.map(|part| solid(part.posed.clone())).collect()
}

/// The place where a ball of this size only touches the shape, if it is too deep in it here.
fn pushed_out(shape: &TaperedCapsule, p: Vec3, radius: f32) -> Vec3 {
    let height = |p: Vec3| shape.distance(p).value;
    let deep = radius - height(p);
    if deep <= 0.0 {
        return p;
    }
    let h = 0.05 * radius;
    let slope = Vec3::AXES.map(|axis| height(p + axis * h) - height(p - axis * h));
    p + Vec3::from_array(slope).normalize_or_zero() * deep
}

/// How close a ray comes to any of these shapes. Not over 0 if it hits one.
fn gap(shapes: &[&TaperedCapsule], from: Vec3, ray: Vec3, far: f32) -> f32 {
    let mut nearest = f32::INFINITY;
    let mut t = 0.0;
    while t < far {
        let away = distance(shapes, from + ray * t);
        nearest = nearest.min(away);
        if away <= 0.0 || away == f32::INFINITY {
            break;
        }
        // Small steps near the edge, to see how close it really is.
        t += away.max(2e-3 * far);
    }
    nearest
}

/// Where a ball of this size on a ray first touches one of the shapes.
fn touch(shapes: &[&TaperedCapsule], from: Vec3, ray: Vec3, far: f32, radius: f32) -> Option<f32> {
    let mut t = 0.0;
    while t < far {
        let away = distance(shapes, from + ray * t) - radius;
        if away < 1e-3 * radius {
            return Some(t);
        }
        if away == f32::INFINITY {
            return None;
        }
        t += away.max(0.02 * radius);
    }
    None
}

/// Where a joint is in a list of all of them.
fn at(joints: &[(JointId, Vec3)], joint: JointId) -> Vec3 {
    let mut joints = joints.iter();
    let found = joints.find(|(other, _)| *other == joint);
    found.map_or(Vec3::ZERO, |(_, at)| *at)
}

fn distance(shapes: &[&TaperedCapsule], p: Vec3) -> f32 {
    let away = shapes.iter().map(|shape| shape.distance(p).step());
    away.fold(f32::INFINITY, f32::min)
}

impl Grab {
    /// Whether this changes the pose and not the body.
    pub(super) fn poses(&self) -> bool {
        // Nothing holds the root, so moving it moves the whole creature. Pins do.
        let is_held = self.pull == Pull::Draw || !self.pose.pins().is_empty();
        self.tool == Tool::Pose && (self.joint != Armature::ROOT || is_held)
    }
}

impl Studio {
    /// What the next drag with the Pose tool does.
    pub fn pull_kind(&self) -> Pull {
        self.pulling
    }

    pub fn set_pull_kind(&mut self, pull: Pull) {
        self.pulling = pull;
    }

    /// The line that a limb is being laid along.
    pub fn drawn_line(&self) -> Vec<Vec3> {
        let line = self.grab.as_ref().and_then(|grab| grab.line.as_ref());
        line.map_or_else(Vec::new, Line::places)
    }

    /// Goes on with the line of the limb in hand, if one is being drawn.
    pub(super) fn draw_on(&self, grab: &mut Grab, eye: Vec3, to: Vec3) {
        let armature = &grab.before.armature;
        if let Some(bud) = grab.bud
            && self.growth == Growth::Draw
        {
            let radius = bud.radius * grab.thicker * self.drawn.reach();
            let mut line = match grab.line.take() {
                Some(line) => line,
                None => Line::growing(armature, grab, radius),
            };
            line.go(eye, to);
            grab.line = Some(line);
            return;
        }
        if grab.pull != Pull::Draw || grab.tool != Tool::Pose {
            return;
        }
        // The end of a limb has nothing beyond it to lay down.
        if armature.is_tip(grab.joint) {
            grab.pull = Pull::Reach;
            return;
        }
        let mut line = match grab.line.take() {
            Some(line) => line,
            None => Line::new(armature, grab, to - grab.from),
        };
        line.go(eye, to);
        grab.line = Some(line);
    }

    /// Poses the limb in hand.
    pub(super) fn pose_limb(&mut self, grab: &Grab) {
        let armature = &grab.before.armature;
        let (pose, joint, to) = (&grab.pose, grab.joint, grab.to);
        self.pose = match grab.pull {
            Pull::Draw => {
                let line = grab.line.as_ref().map(Line::places).unwrap_or_default();
                let start = line.first().copied().unwrap_or_default();
                let thick = armature.joint_at_rest(joint).radius;
                let toward = line.iter().find(|at| at.distance(start) > thick);
                let Some(toward) = toward else {
                    self.pose = pose.clone();
                    return;
                };
                let toward = (*toward - start).normalize_or_zero();
                let limb = armature.limb_from(pose, joint, toward);
                armature.lay(pose, &limb, &line)
            }
            Pull::Stretch => armature.stretch_to(pose, joint, to),
            Pull::Crack => armature.crack(pose, joint, to),
            Pull::Reach if grab.swings => armature.swing(pose, joint, to, grab.facing),
            Pull::Reach if pose.pins().is_empty() => armature.reach(pose, joint, to, grab.facing),
            Pull::Reach => {
                // The body in between moves too, so both sides are pulled at once.
                let mut pulls = vec![(joint, to)];
                let twin = self.other(armature.name(joint));
                if let Some(twin) = twin.and_then(|twin| armature.find(&twin))
                    && !self.is_tied_across(joint)
                {
                    let from = at(&armature.joints(pose), twin);
                    pulls.push((twin, from + mirrored(to - grab.from)));
                }
                self.pose = armature.reach_pinned(pose, &pulls, grab.facing);
                return;
            }
        };
        self.pose_along(pose, joint, false);
    }

    /// Whether a handle's joint stays where it is while others are pulled.
    pub fn is_pinned(&self, handle: usize) -> bool {
        self.pose.is_pinned(self.handles[handle].joint)
    }

    /// Pins a handle's joint where it is, or lets it go, on both sides if the mirror is on.
    pub fn set_pinned(&mut self, handle: usize, is_pinned: bool) {
        let joint = self.handles[handle].joint;
        self.repin(&[joint], |pose, joint| {
            pose.set_pin(joint, is_pinned);
        });
    }

    /// Lets all pins go.
    pub fn unpin(&mut self) {
        let pins = self.pose.pins().to_vec();
        self.repin(&pins, |pose, joint| {
            pose.set_pin(joint, false);
        });
    }

    /// Whether the joint of a handle was forced past its limits.
    pub fn is_broken(&self, handle: usize) -> bool {
        self.pose.is_broken(self.handles[handle].joint)
    }

    /// Holds a broken joint to its limits again.
    pub fn heal(&mut self, handle: usize) {
        let joint = self.handles[handle].joint;
        self.repin(&[joint], |pose, joint| {
            pose.set_broken(joint, false);
        });
    }

    /// Changes what is marked in the pose, on both sides if the mirror is on.
    fn repin(&mut self, joints: &[JointId], change: impl Fn(&mut Pose, JointId)) {
        self.stop_playing();
        let before = self.pose.clone();
        for joint in joints {
            change(&mut self.pose, *joint);
            let twin = self.other(self.armature.name(*joint));
            if let Some(twin) = twin.and_then(|twin| self.armature.find(&twin)) {
                change(&mut self.pose, twin);
            }
        }
        self.note_pose(before);
        self.repose();
    }

    /// Where the pins are.
    pub fn pins(&self) -> Vec<Vec3> {
        let pinned = self.handles.iter();
        let pinned = pinned.filter(|handle| self.pose.is_pinned(handle.joint));
        pinned.map(|handle| handle.position).collect()
    }

    /// Where joints are forced past their limits.
    pub fn cracks(&self) -> Vec<Vec3> {
        let broken = self.handles.iter();
        let broken = broken.filter(|handle| self.pose.is_broken(handle.joint));
        broken.map(|handle| handle.position).collect()
    }

    /// Keeps what is pinned where it is on the way from rest to a pose, if it stands in the
    /// same place in both.
    pub(super) fn planted(&self, pose: Pose, goal: &Pose) -> Pose {
        if goal.pins().is_empty() {
            return pose;
        }
        let [rest, end] = [&Pose::default(), goal].map(|pose| self.armature.joints(pose));
        let (_, size) = self.flesh().bounding_sphere();
        let planted = goal.pins().iter().filter_map(|pin| {
            let [from, to] = [&rest, &end].map(|joints| at(joints, *pin));
            (from.distance(to) < PLANTED * size).then_some((*pin, to))
        });
        let planted: Vec<_> = planted.collect();
        if planted.is_empty() {
            return pose;
        }
        self.armature.plant(&pose, &planted, Vec3::Z)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use flesh_creature::Document;

    use super::*;
    use crate::{Drawn, OrbitCamera};

    /// A walker with a long neck, and a tentacle next to a pole of a leg.
    const BEAST: &str = "creature beast {
    anatomy {
        bone spine {
            points = [(0, 1, 0), (0, 1.4, 0), (0, 1.6, 0), (0, 1.8, 0)]
            radius = 0.08
        }
        bone leg_left {
            parent = spine.points[0]
            points = [(0.12, 0, 0), (0.12, -0.45, 0), (0.12, -0.9, 0)]
            radius = 0.05
        }
        bone leg_right {
            parent = spine.points[0]
            points = [(-0.12, 0, 0), (-0.12, -0.45, 0), (-0.12, -0.9, 0)]
            radius = 0.05
        }
        bone feeler {
            parent = spine.points[1]
            points = [(0.3, 0, 0), POINTS]
            radius = 0.02
        }
    }
}";

    fn beast(name: &str) -> (Studio, OrbitCamera, PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let points = (1..=30).map(|i| format!("({}, 0, 0)", 0.3 + 0.05 * i as f32));
        let points = points.collect::<Vec<_>>().join(", ");
        std::fs::write(&path, BEAST.replace("POINTS", &points)).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        studio.set_clean();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera, folder)
    }

    fn place(studio: &Studio, name: &str) -> Vec3 {
        studio.handles()[studio.handle_named(name).unwrap()].position
    }

    /// Drags a joint past these places, as seen from the front.
    fn drag(studio: &mut Studio, camera: &OrbitCamera, name: &str, pull: Pull, by: &[Vec3]) {
        studio.set_pull_kind(pull);
        let from = place(studio, name);
        let ray = |p: Vec3| (p - camera.eye()).normalize();
        studio.grab(
            studio.handle_named(name).unwrap(),
            camera,
            ray(from),
            Tool::Pose,
        );
        for by in by {
            studio.pull(camera.eye(), ray(from + *by), flesh_kernel::Follow::Limb);
        }
        studio.drop_joint();
    }

    fn pin(studio: &mut Studio, name: &str) {
        studio.set_pinned(studio.handle_named(name).unwrap(), true);
    }

    #[test]
    fn a_body_crouches_on_pinned_feet_and_all_of_it_is_saved() {
        let (mut studio, camera, folder) = beast("crouch");
        pin(&mut studio, "leg_left.2");
        assert_eq!(studio.pins().len(), 2, "the mirror pins the other foot too");
        let feet = ["leg_left.2", "leg_right.2"];
        let before = feet.map(|foot| place(&studio, foot));
        let text = studio.document.as_ref().unwrap().text();
        drag(
            &mut studio,
            &camera,
            "spine.0",
            Pull::Reach,
            &[Vec3::new(0.06, -0.25, 0.0)],
        );
        assert!(place(&studio, "spine.0").distance(Vec3::new(0.06, 0.75, 0.0)) < 3e-3);
        for (foot, before) in feet.iter().zip(before) {
            assert!(place(&studio, foot).distance(before) < 1e-3);
        }
        assert_eq!(studio.document.as_ref().unwrap().text(), text, "only posed");
        studio.save().unwrap();
        let path = folder.join("beast.flesh");
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        for name in ["spine.3", "leg_left.1", "leg_right.2"] {
            assert!(place(&again, name).distance(place(&studio, name)) < 1e-3);
        }
        // The feet stay planted on the way there.
        for amount in [0.2, 0.5, 0.8] {
            again.play(amount, 0.0);
            for (foot, before) in feet.iter().zip(before) {
                let slid = place(&again, foot).distance(before);
                assert!(slid < 2e-3, "slid by {slid} at {amount}");
            }
        }
        again.stop_playing();
        studio.undo();
        assert!(place(&studio, "spine.0").distance(Vec3::Y) < 1e-5);
        assert_eq!(studio.pins().len(), 2);
        studio.undo();
        assert!(studio.pins().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_line_across_a_leg_winds_the_limb_around_it() {
        let (mut studio, camera, folder) = beast("wind");
        let from = place(&studio, "feeler.0");
        // Down to the leg, and back and forth across it on the way to the foot.
        let leg = 0.12;
        let mut line = vec![Vec3::new(leg + 0.14, 0.85, 0.0)];
        for i in 0..4 {
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            line.push(Vec3::new(leg + 0.085 * side, 0.78 - 0.1 * i as f32, 0.0));
        }
        let line: Vec<Vec3> = line.into_iter().map(|at| at - from).collect();
        drag(&mut studio, &camera, "feeler.0", Pull::Draw, &line);
        // How far around the leg it went, all in all.
        let mut wound = 0.0;
        let mut last: Option<f32> = None;
        for i in 0..=30 {
            let at = place(&studio, &format!("feeler.{i}"));
            let out = Vec3::new(at.x - leg, 0.0, at.z);
            if at.y > 0.84 || at.y < 0.45 {
                continue;
            }
            assert!(out.length() > 0.05, "feeler.{i} is in the leg at {at}");
            let way = out.z.atan2(out.x);
            if let Some(last) = last {
                let turn = (way - last).sin().atan2((way - last).cos());
                wound += turn;
            }
            last = Some(way);
        }
        assert!(
            wound.abs() > 1.2 * std::f32::consts::TAU,
            "only wound by {wound}"
        );
        assert!(studio.is_posed());
        studio.undo();
        assert!(!studio.is_posed());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_circle_drawn_on_the_spot_coils_without_running_into_itself() {
        let (mut studio, camera, folder) = beast("coil");
        let round = |i: usize| {
            let turn = std::f32::consts::TAU * i as f32 / 24.0;
            Vec3::new(0.09 * turn.sin(), 0.09 - 0.09 * turn.cos(), 0.0)
        };
        let line: Vec<Vec3> = (1..=60).map(round).collect();
        drag(&mut studio, &camera, "feeler.0", Pull::Draw, &line);
        let places: Vec<Vec3> = (0..=26)
            .map(|i| place(&studio, &format!("feeler.{i}")))
            .collect();
        for i in 0..places.len() {
            for j in i + 4..places.len() {
                let apart = places[i].distance(places[j]);
                assert!(apart > 0.03, "{i} and {j} are {apart} apart");
            }
        }
        assert!(places[26].distance(places[0]) < 0.35);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_neck_stretches_and_a_knee_cracks_on_both_sides() {
        let (mut studio, camera, folder) = beast("force");
        let up = Vec3::new(0.0, 0.3, 0.0);
        drag(&mut studio, &camera, "spine.3", Pull::Stretch, &[up]);
        assert!(place(&studio, "spine.3").distance(Vec3::new(0.0, 2.1, 0.0)) < 2e-3);
        let knee = studio.handle_named("leg_left.1").unwrap();
        studio.set_turning_kind(knee, crate::Kind::Hinge);
        drag(
            &mut studio,
            &camera,
            "leg_left.2",
            Pull::Crack,
            &[Vec3::new(0.3, 0.3, 0.0)],
        );
        assert_eq!(studio.cracks().len(), 2);
        let [left, right] = ["leg_left.2", "leg_right.2"].map(|name| place(&studio, name));
        assert!(left.x > 0.3 && left.distance(mirrored(right)) < 1e-3);
        studio.save().unwrap();
        let path = folder.join("beast.flesh");
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        for name in ["spine.3", "leg_left.2", "leg_right.2"] {
            assert!(place(&again, name).distance(place(&studio, name)) < 2e-3);
        }
        studio.heal(knee);
        assert!(studio.cracks().is_empty());
        assert!(place(&studio, "leg_left.2").x < 0.2);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Draws a new limb with Grow, out of a joint and past these places seen from the front.
    fn draw_limb(studio: &mut Studio, camera: &OrbitCamera, name: &str, by: &[Vec3]) {
        studio.set_growth(Growth::Draw);
        let from = place(studio, name);
        let ray = |p: Vec3| (p - camera.eye()).normalize();
        let handle = studio.handle_named(name).unwrap();
        studio.grab(handle, camera, ray(from), Tool::Grow);
        for by in by {
            studio.pull(camera.eye(), ray(from + *by), flesh_kernel::Follow::Limb);
        }
        studio.drop_joint();
    }

    fn count(studio: &Studio, limb: &str) -> usize {
        let named = |i: &usize| studio.handle_named(&format!("{limb}.{i}")).is_some();
        (1..).take_while(named).count()
    }

    #[test]
    fn a_limb_grows_along_a_drawn_line() {
        let (mut studio, camera, folder) = beast("curl");
        studio.set_mirror(false);
        // A horn that curls in a circle.
        let curl = (1..=24).map(|i| {
            let turn = i as f32 * 0.2;
            Vec3::new(0.3 * turn.sin(), 0.3 * (1.0 - turn.cos()), 0.0)
        });
        let curl: Vec<_> = curl.collect();
        draw_limb(&mut studio, &camera, "spine.3", &curl);
        let from = Vec3::new(0.0, 1.8, 0.0);
        let limb = match count(&studio, "limb") {
            0 => "spine",
            _ => "limb",
        };
        let joints = count(&studio, limb);
        assert!((5..=20).contains(&joints), "{joints} joints");
        let tip = place(&studio, &format!("{limb}.{joints}"));
        let end = from + *curl.last().unwrap();
        assert!(tip.with_z(0.0).distance(end) < 0.03, "{tip} is not {end}");
        let text = studio.document.as_ref().unwrap().text();
        studio.save().unwrap();
        let path = folder.join("beast.flesh");
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(count(&again, limb), joints);
        studio.undo();
        assert_ne!(studio.document.as_ref().unwrap().text(), text);
        assert!(count(&studio, limb) < joints);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_drawn_limb_has_a_twin_and_winds_around_a_leg() {
        let (mut studio, camera, folder) = beast("vine");
        let from = place(&studio, "spine.1");
        // Out of the chest to the leg, and back and forth across it.
        let mut line = vec![Vec3::new(0.3, 1.3, 0.0), Vec3::new(0.3, 0.8, 0.0)];
        for i in 0..4 {
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            line.push(Vec3::new(0.12 + 0.1 * side, 0.7 - 0.1 * i as f32, 0.0));
        }
        let line: Vec<_> = line.into_iter().map(|at| at - from).collect();
        draw_limb(&mut studio, &camera, "spine.1", &line);
        let joints = count(&studio, "limb_left");
        assert!(joints > 5, "{joints} joints");
        assert_eq!(count(&studio, "limb_right"), joints);
        let mut sides = [false; 2];
        for i in 1..=joints {
            let at = place(&studio, &format!("limb_left.{i}"));
            let twin = place(&studio, &format!("limb_right.{i}"));
            assert!(at.distance(twin * Vec3::new(-1.0, 1.0, 1.0)) < 1e-3);
            if (at.x - 0.12).abs() < 0.06 && at.y < 0.75 {
                sides[usize::from(at.z > 0.0)] = true;
            }
        }
        assert_eq!(sides, [true; 2], "it passes the leg in front and behind");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_very_long_line_grows() {
        let (mut studio, camera, folder) = beast("long");
        studio.set_mirror(false);
        let spiral = (1..=200).map(|i| {
            let turn = i as f32 * 0.15;
            Vec3::new(turn.sin(), turn.cos(), 0.0) * (0.02 * turn)
        });
        draw_limb(&mut studio, &camera, "spine.3", &spiral.collect::<Vec<_>>());
        assert!(count(&studio, "spine") > 20);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn strands_twist_into_a_rope_and_do_not_run_into_each_other() {
        let (mut studio, camera, folder) = beast("rope");
        studio.set_drawn(Drawn {
            strands: 3,
            coil: 0.0,
            tip: 1.0,
        });
        // Down the middle of the back, so there is one rope and not two.
        draw_limb(&mut studio, &camera, "spine.3", &[Vec3::new(0.0, 0.8, 0.0)]);
        let limbs = ["limb", "limb2", "limb3"];
        let counts = limbs.map(|limb| count(&studio, limb));
        assert!(counts.iter().all(|count| *count > 6), "{counts:?}");
        assert_eq!(count(&studio, "limb4") + count(&studio, "limb_left"), 0);
        // As far apart as they are thick, once they are out of the body.
        let line = |limb: &str, joints: usize| -> Vec<Vec3> {
            let places = (1..=joints).map(|i| place(&studio, &format!("{limb}.{i}")));
            places.collect()
        };
        let thick = studio.thickness(studio.handle_named("limb.3").unwrap());
        let [a, b] = [0, 1].map(|i| line(limbs[i], counts[i]));
        for p in a.iter().filter(|p| p.y > 2.1 && p.y < 2.5) {
            let gaps = b.windows(2).map(|pair| {
                let along = pair[1] - pair[0];
                let t = (*p - pair[0]).dot(along) / along.length_squared();
                p.distance(pair[0] + along * t.clamp(0.0, 1.0))
            });
            let gap = gaps.fold(f32::INFINITY, f32::min);
            assert!((1.6..2.8).contains(&(gap / thick)), "{gap} for {thick}");
        }
        studio.undo();
        assert_eq!(count(&studio, "limb") + count(&studio, "limb2"), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_long_rope_is_laid_loosely_and_not_cut_short() {
        for (strands, coil) in [(5, 0.0), (1, 4.0), (3, 1.5)] {
            let (mut studio, camera, folder) = beast("long rope");
            studio.set_drawn(Drawn {
                strands,
                coil,
                tip: 0.3,
            });
            let before = studio.handles().len();
            let line = [0.8, 1.6, 2.4, 3.2].map(|y| Vec3::new(0.0, y, 0.0));
            draw_limb(&mut studio, &camera, "spine.3", &line);
            let made = studio.handles().len() - before;
            assert!((8..=72).contains(&made), "{made} for {strands} strands");
            let top = studio.handles().iter().map(|h| h.position.y);
            let top = top.fold(0.0, f32::max);
            assert!(top > 4.6, "{top} for {strands} strands");
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn a_coil_stays_round_when_the_mirror_is_on() {
        let (mut studio, camera, folder) = beast("spring");
        studio.set_drawn(Drawn {
            strands: 1,
            coil: 2.0,
            tip: 0.5,
        });
        draw_limb(&mut studio, &camera, "spine.3", &[Vec3::new(0.0, 0.7, 0.0)]);
        let places: Vec<_> = studio.handles().iter().map(|h| h.position).collect();
        let above = || places.iter().filter(|p| p.y > 1.95);
        let wide = |of: fn(&Vec3) -> f32| {
            let [low, high] =
                [f32::min, f32::max].map(|pick| above().map(of).reduce(pick).unwrap());
            high - low
        };
        let [x, z] = [wide(|p| p.x), wide(|p| p.z)];
        assert!(x > 0.1 && z > 0.1, "{x} {z}");
        // On the side it makes a pair.
        draw_limb(
            &mut studio,
            &camera,
            "leg_left.1",
            &[Vec3::new(0.5, 0.1, 0.0)],
        );
        let right = studio.handles().iter().filter(|h| h.position.x < -0.4);
        assert!(right.count() > 3);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
