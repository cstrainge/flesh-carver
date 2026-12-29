//! Opening eyes in the skin, and moving them around.

use std::{f32::consts::TAU, sync::Arc};

use flesh_creature::Called;
use flesh_kernel::{Eye, Field, Pupil, Seat, Side, Vec2, Vec3};

use super::{Body, Change, Studio};
use crate::{Dial, OrbitCamera};

/// The radius of a first eye, relative to how far the skin there is from the bone.
const SIZE: f32 = 0.3;
/// The smallest and largest eyes, in meters.
const SIZES: [f32; 2] = [0.002, 0.08];
/// How near the middle an eye has to be to be the only one, relative to its size. Any nearer
/// and two would run into each other.
const MIDDLE: f32 = 0.9;
/// The lids count as the eye too, up to here from its middle, relative to its size.
const LIDS: f32 = 1.25;
/// A press this far out from the middle, relative to the edge of the opening, pulls the edge.
const EDGE: f32 = 0.75;
/// How near and how far from the middle the edge can be, and how near its points are to each
/// other, in radians.
const EDGES: [f32; 2] = [0.1, 1.0];
const APART: f32 = 0.12;
/// Seen more from the side than this, a pull at an edge takes it away from the face and not
/// along the skin.
const ASIDE: f32 = 0.6;
/// What the points beside one that is pulled away from the face go along by.
const ALONG: f32 = 0.5;
/// How deep a socket is, for a ball of the usual depth.
const SOCKET: f32 = 1.5;

/// An eye in the hand, or one that is being tuned.
pub(crate) struct EyeGrab {
    before: Body,
    /// The body without this eye and its twin, to feel for the skin.
    bare: Field,
    /// `None` while it is new.
    name: Option<Arc<str>>,
    eye: Eye,
    /// From the bone it looks out of to the skin.
    far: f32,
    /// The point of its rim that is being pulled.
    corner: Option<usize>,
    /// If that goes away from the face: where it was grabbed and how much the edge stood out.
    out: Option<(Vec3, Vec<f32>)>,
}

/// Something about an eye that a dial changes.
struct Knob {
    label: &'static str,
    range: [f32; 2],
    get: fn(&Eye) -> f32,
    set: fn(&mut Eye, f32),
    /// What it is called in a pose, after the name of the eye.
    posed: Option<&'static str>,
}

impl Knob {
    fn new(
        label: &'static str,
        range: [f32; 2],
        get: fn(&Eye) -> f32,
        set: fn(&mut Eye, f32),
    ) -> Self {
        Self {
            label,
            range,
            get,
            set,
            posed: None,
        }
    }

    fn posed(self, part: &'static str) -> Self {
        Self {
            posed: Some(part),
            ..self
        }
    }

    /// Those that do anything for an eye.
    fn all(eye: &Eye) -> Vec<Self> {
        let mut all = vec![Self::new("Size", SIZES, |e| e.size, |e, to| e.size = to)];
        if eye.lids > 0 {
            all.push(Self::new("Open", [0.0, 1.0], |e| e.open, |e, to| e.open = to).posed(""));
        }
        let lids = |e: &mut Eye, to: f32| e.lids = to.round() as usize;
        all.extend([
            Self::new("Angry", [-0.8, 0.8], |e| e.tilt, |e, to| e.tilt = to),
            Self::new(
                "Lids",
                [0.0, Eye::MOST_LIDS as f32],
                |e| e.lids as f32,
                lids,
            ),
        ]);
        if eye.lids > 0 {
            let set = |e: &mut Eye, to: f32| e.lids_from = to;
            all.push(Self::new("Lids from", [0.0, TAU], |e| e.lids_from, set));
        }
        if eye.lids == 2 {
            all.push(Self::new(
                "Meet",
                [-0.5, 0.5],
                |e| e.meet,
                |e, to| e.meet = to,
            ));
        }
        all.push(Self::new(
            "Sunk",
            [-0.2, 1.2],
            |e| e.sunk,
            |e, to| e.sunk = to,
        ));
        all.push(Self::new(
            "Stands out",
            [0.0, Eye::MOST_LIFT],
            |e| e.lift.iter().copied().fold(0.0, f32::max),
            |e, to| {
                let most = e.lift.iter().copied().fold(0.0, f32::max);
                let new = |i: usize| match e.lift.get(i) {
                    Some(lift) if most > 0.0 => lift * to / most,
                    _ => to,
                };
                let is_flat = to < 0.005;
                e.lift = (0..e.rim.len()).filter(|_| !is_flat).map(new).collect();
            },
        ));
        if eye.has_ball {
            let look = [-0.8, 0.8];
            all.extend([
                Self::new("Look ahead", look, |e| e.look.x, |e, to| e.look.x = to)
                    .posed(".look_front"),
                Self::new("Look up", look, |e| e.look.y, |e, to| e.look.y = to).posed(".look_up"),
                Self::new("Bulge", [0.0, 1.0], |e| e.bulge, |e, to| e.bulge = to),
            ]);
        } else {
            all.push(Self::new(
                "Depth",
                [0.1, 2.0],
                |e| e.depth,
                |e, to| e.depth = to,
            ));
        }
        all
    }
}

impl Studio {
    /// Takes one in hand by name, or by that of its head.
    #[cfg(test)]
    pub(crate) fn tune_this_eye(&mut self, name: &str) {
        self.eye_in_hand = Some(name.into());
    }

    fn eye_named(&self, name: &str) -> Option<&Eye> {
        self.armature.eyes().iter().find(|eye| *eye.name == *name)
    }

    /// The eye under a ray, by its ball or its lids.
    pub fn eye_under(&self, origin: Vec3, ray: Vec3) -> Option<Arc<str>> {
        let hit = self.seen().raycast(origin, ray)?;
        let away = |eye: &flesh_kernel::PosedEye| {
            eye.entered(origin, ray, hit).distance(eye.center) / eye.size
        };
        let eyes = self.flesh().eyes().iter().filter(|eye| away(eye) < LIDS);
        let nearest = eyes.min_by(|a, b| away(a).total_cmp(&away(b)));
        nearest.map(|eye| eye.name.clone())
    }

    /// Takes hold of the eye under a ray, or opens a new one there. Returns false if there
    /// is no skin.
    pub fn eye_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        if let Some(name) = self.eye_under(camera.eye(), ray) {
            self.eye_in_hand = Some(name.clone());
            let corner = self.corner_under(camera.eye(), ray, &name);
            let out = corner.and_then(|_| self.pulls_out(camera.eye(), ray, &name));
            let Some(grab) = self.hold_eye(&name) else {
                return false;
            };
            self.take_hold(EyeGrab {
                corner,
                out,
                ..grab
            });
            return true;
        }
        let hit = self.seen().raycast(camera.eye(), ray);
        let hit = hit.filter(|hit| !self.flesh().is_hard_at(*hit));
        let Some((eye, hit)) = hit.and_then(|hit| Some((self.new_eye(hit)?, hit))) else {
            return false;
        };
        let far = depth_of(self.flesh(), &eye, hit);
        let grab = EyeGrab {
            before: self.body(),
            bare: self.flesh().clone(),
            name: None,
            eye,
            far,
            corner: None,
            out: None,
        };
        self.show_eye(&grab);
        self.take_hold(grab);
        true
    }

    /// An eye like the last one.
    fn new_eye(&self, hit: Vec3) -> Option<Eye> {
        let eye = Eye::on("new", self.flesh(), hit, 1.0)?;
        let last = self.eye_in_hand.as_ref();
        let last = last.and_then(|name| self.eye_named(name));
        let last = last.or(self.armature.eyes().last());
        let size = || {
            let bone = &self.flesh().part(&eye.home)?.posed;
            let seat = bone.start().lerp(bone.end(), eye.along);
            Some((SIZE * hit.distance(seat)).clamp(SIZES[0], SIZES[1]))
        };
        Some(match last {
            Some(last) => Eye {
                name: eye.name,
                home: eye.home,
                along: eye.along,
                toward: eye.toward,
                ..last.clone()
            },
            None => Eye {
                size: size()?,
                ..eye
            },
        })
    }

    fn hold_eye(&self, name: &Arc<str>) -> Option<EyeGrab> {
        let before = self.body();
        let mut bare = before.armature.clone();
        bare.remove_eye(name);
        if let Some(twin) = self.other(name) {
            bare.remove_eye(&twin);
        }
        let eye = self.eye_named(name)?.clone();
        let mut posed = self.flesh().eyes().iter();
        let center = posed.find(|eye| eye.name == *name)?.center;
        Some(EyeGrab {
            bare: bare.compile_posed(&self.pose).ok()?,
            before,
            name: Some(name.clone()),
            far: depth_of(self.flesh(), &eye, center),
            eye,
            corner: None,
            out: None,
        })
    }

    /// The point of the rim of an eye that a press there would pull.
    fn corner_under(&self, origin: Vec3, ray: Vec3, name: &str) -> Option<usize> {
        let hit = self.seen().raycast(origin, ray)?;
        let mut eyes = self.flesh().eyes().iter();
        let eye = eyes.find(|eye| *eye.name == *name)?;
        let (at, share) = eye.on_rim(eye.entered(origin, ray, hit));
        let rim = &self.eye_named(name)?.rim;
        let away = |i: &usize| at.angle_to(rim[*i].truncate()).abs();
        let nearest = (0..rim.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
        nearest.filter(|_| share > EDGE)
    }

    /// Whether a press would pull the edge of an eye and not all of it.
    pub fn is_on_edge(&self, origin: Vec3, ray: Vec3) -> bool {
        let name = self.eye_under(origin, ray);
        name.is_some_and(|name| self.corner_under(origin, ray, &name).is_some())
    }

    /// Where the edge of an eye is held, and how much it stands out at each point, if it is
    /// seen from the side.
    fn pulls_out(&self, origin: Vec3, ray: Vec3, name: &str) -> Option<(Vec3, Vec<f32>)> {
        let hit = self.flesh.raycast(origin, ray)?;
        let mut eyes = self.flesh.eyes().iter();
        let out = eyes.find(|eye| *eye.name == *name)?.turn * Vec3::Z;
        let eye = self.eye_named(name)?;
        let lift = match eye.lift.is_empty() {
            true => vec![0.0; eye.rim.len()],
            false => eye.lift.to_vec(),
        };
        (ray.dot(out).abs() < ASIDE).then_some((hit, lift))
    }

    /// Pulls a point of the rim away from the face.
    fn pull_out(&self, grab: &mut EyeGrab, corner: usize, origin: Vec3, ray: Vec3) {
        let mut eyes = self.flesh.eyes().iter();
        let eye = eyes.find(|eye| Some(&eye.name) == grab.name.as_ref());
        let (Some(eye), Some((held, lift))) = (eye, &grab.out) else {
            return;
        };
        // How far along the way out it comes closest to the ray.
        let out = eye.turn * Vec3::Z;
        let across = out.dot(ray);
        let from = *held - origin;
        let far = (across * from.dot(ray) - from.dot(out)) / (1.0 - across * across);
        let far = far / grab.eye.size;
        let mut lift = lift.clone();
        let count = lift.len();
        for (point, share) in [
            (corner, 1.0),
            (corner + 1, ALONG),
            (corner + count - 1, ALONG),
        ] {
            // Sharp corners hold the lids together.
            let point = point % count;
            if share == 1.0 || grab.eye.rim[point].z < 0.5 {
                lift[point] = (lift[point] + share * far).clamp(0.0, Eye::MOST_LIFT);
            }
        }
        let is_flat = lift.iter().all(|lift| *lift < 0.005);
        grab.eye.lift = if is_flat { Vec::new() } else { lift }.into();
    }

    /// Pulls a point of the rim to a ray.
    fn pull_corner(&self, grab: &mut EyeGrab, corner: usize, origin: Vec3, ray: Vec3) -> bool {
        let mut eyes = self.flesh().eyes().iter();
        let Some(eye) = eyes.find(|eye| Some(&eye.name) == grab.name.as_ref()) else {
            return false;
        };
        let out = eye.turn * Vec3::Z;
        let along = (eye.center + out * eye.size - origin).dot(out) / ray.dot(out);
        if !(along.is_finite() && along > 0.0) {
            return false;
        }
        let (to, _) = eye.on_rim(origin + ray * along);
        let mut rim = grab.eye.rim.to_vec();
        let count = rim.len();
        let old = rim[corner].truncate();
        // It stays between its neighbors.
        let room = |i: usize| old.angle_to(rim[i % count].truncate());
        let turn = old.angle_to(to);
        let least = room(corner + count - 1) + APART;
        let most = room(corner + 1) - APART;
        if !turn.is_finite() || least > most {
            return false;
        }
        let way = Vec2::from_angle(turn.clamp(least, most)).rotate(old.normalize());
        let at = way * to.length().clamp(EDGES[0], EDGES[1] - 1e-3);
        rim[corner] = at.extend(rim[corner].z);
        grab.eye.rim = rim.into();
        true
    }

    /// Moves the eye in hand over the skin, to where a ray meets it.
    pub fn eye_drag(&mut self, origin: Vec3, ray: Vec3) {
        let Some(mut grab) = self.in_hand.take::<EyeGrab>() else {
            return;
        };
        if let (Some(corner), true) = (grab.corner, grab.out.is_some()) {
            self.pull_out(&mut grab, corner, origin, ray);
            self.show_eye(&grab);
            self.take_hold(grab);
            return;
        }
        if let Some(corner) = grab.corner {
            if self.pull_corner(&mut grab, corner, origin, ray) {
                self.show_eye(&grab);
            }
            self.take_hold(grab);
            return;
        }
        let hit = grab.bare.raycast(origin, ray);
        let there = hit.and_then(|hit| Some((Eye::on("new", &grab.bare, hit, 1.0)?, hit)));
        if let Some((there, hit)) = there {
            grab.far = depth_of(&grab.bare, &there, hit);
            grab.eye = Eye {
                home: there.home,
                along: there.along,
                toward: there.toward,
                ..grab.eye
            };
            self.show_eye(&grab);
        }
        self.take_hold(grab);
    }

    /// Makes the eye in hand bigger or smaller.
    pub fn eye_wheel(&mut self, factor: f32) {
        self.tune_eye(|eye| eye.size = (eye.size * factor).clamp(SIZES[0], SIZES[1]));
    }

    /// Lets go of an eye, as one step to undo.
    pub fn eye_release(&mut self) {
        self.face_release();
        let Some(grab) = self.in_hand.take::<EyeGrab>() else {
            return;
        };
        if self.armature.eyes() == grab.before.armature.eyes() {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            return;
        }
        let change = Change::Shape(grab.before);
        self.changes.push((self.strokes.len(), change));
        self.undone.clear();
        if let Some(document) = &mut self.document {
            document.release();
        }
    }

    /// Puts the eye in hand on the body as it was before, and its twin if the mirror is on.
    /// One from the middle becomes two as soon as they have room side by side.
    fn show_eye(&mut self, grab: &EyeGrab) {
        let body = &grab.before.armature;
        let mut eye = grab.eye.clone();
        let is_twin = |name: &Arc<str>| self.other(name).is_some();
        let has_twin = grab.name.as_ref().is_some_and(is_twin);
        let is_in_middle = |home: &str| body.find(home).is_some_and(|home| body.is_in_middle(home));
        let aside = grab.far * eye.toward.x.abs() / eye.toward.length();
        if self.mirror && !has_twin && is_in_middle(&eye.home) && aside < MIDDLE * eye.size {
            eye.toward.x = 0.0;
        }
        let twin = eye.twin(body).filter(|_| self.mirror);
        let old = grab.name.as_ref();
        let was_alone = |name: &Arc<str>| {
            let old = body.eyes().iter().find(|eye| eye.name == *name);
            // What an expression does with it would be lost.
            let is_it = |part: &str| part.split('.').next() == Some(name);
            let mut expressions = body.expressions().iter();
            let is_used = expressions.any(|e| e.openings.iter().any(|(part, _)| is_it(part)));
            !has_twin && !is_used && old.is_some_and(|eye| eye.toward.x == 0.0)
        };
        let split = old.filter(|name| twin.is_some() && was_alone(name));
        let shown = match &grab.name {
            Some(name) if split.is_some() => self.split_eye(body, name, eye, twin),
            Some(name) => {
                self.eye_in_hand = Some(name.clone());
                let twin = twin.zip(self.other(name));
                self.change_eye(body, eye, twin.map(|(twin, name)| Eye { name, ..twin }))
            }
            None => self.open_eye(body, eye, twin),
        };
        if shown.is_some() {
            self.repose();
        }
    }

    fn change_eye(
        &mut self,
        body: &flesh_kernel::Armature,
        eye: Eye,
        twin: Option<Eye>,
    ) -> Option<()> {
        if let Some(document) = &mut self.document {
            document.cancel();
            if !document.set_eye(&eye) {
                document.cancel();
                return None;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_eye(&twin));
            }
            self.armature = document.build().armature?;
        } else {
            self.armature = body.clone();
            for eye in [Some(eye), twin].into_iter().flatten() {
                if let Some(old) = self.armature.eye_mut(&eye.name) {
                    *old = eye;
                }
            }
        }
        Some(())
    }

    /// Two eyes, one on each side, in place of the one called `name`.
    fn split_eye(
        &mut self,
        body: &flesh_kernel::Armature,
        name: &str,
        eye: Eye,
        twin: Option<Eye>,
    ) -> Option<()> {
        self.open_eye(body, eye, twin)?;
        if let Some(document) = &mut self.document {
            document.also(|document| document.delete_eye(name));
            self.armature = document.build().armature?;
        } else {
            self.armature.remove_eye(name);
        }
        Some(())
    }

    fn open_eye(
        &mut self,
        body: &flesh_kernel::Armature,
        mut eye: Eye,
        twin: Option<Eye>,
    ) -> Option<()> {
        let called = match (&twin, Side::of(&eye.home)) {
            (None, _) => Called::Alone,
            (_, Some(side)) => Called::On(side),
            (_, None) => {
                let rest = body.compile().ok()?;
                let seat: Seat = body.seat_at_rest(&rest, &eye.home, eye.along)?;
                let is_left = (seat.turn * eye.toward).x > 0.0;
                Called::On(if is_left { Side::Left } else { Side::Right })
            }
        };
        if let Some(document) = &mut self.document {
            document.cancel();
            let name = document.add_eye(&eye, called)?;
            if let Some(twin) = twin {
                document.also(|document| document.add_eye(&twin, Called::TwinOf(&name)));
            }
            self.armature = document.build().armature?;
            self.eye_in_hand = Some(name.into());
            return Some(());
        }
        self.armature = body.clone();
        let mut names = (1..).map(|i| format!("eye{i}"));
        let name: Arc<str> = names.find(|name| self.eye_named(name).is_none())?.into();
        eye.name = name.clone();
        self.armature.add_eye(eye);
        self.eye_in_hand = Some(name);
        Some(())
    }

    /// The eye that was in hand last.
    pub fn tuned_eye(&self) -> Option<&Eye> {
        self.eye_named(self.eye_in_hand.as_ref()?)
    }

    pub fn eye_dials(&self) -> Vec<Dial> {
        let Some(eye) = self.tuned_eye() else {
            return Vec::new();
        };
        let dials = Knob::all(eye).into_iter().map(|knob| Dial {
            label: knob.label.to_owned(),
            value: match knob.posed {
                Some(part) => self.opening(&format!("{}{part}", eye.name)),
                None => (knob.get)(eye),
            },
            range: knob.range,
        });
        dials.collect()
    }

    pub fn set_eye_dial(&mut self, index: usize, value: f32) {
        let Some(eye) = self.tuned_eye() else {
            return;
        };
        let Some(knob) = Knob::all(eye).into_iter().nth(index) else {
            return;
        };
        if let Some(part) = knob.posed {
            let name: Arc<str> = format!("{}{part}", eye.name).into();
            if self.is_face_posed(&name) {
                return self.turn_face(&name, value);
            }
        }
        self.tune_eye(|eye| (knob.set)(eye, value));
    }

    /// Puts a ball in the opening that was in hand last or takes it out, as one step to
    /// undo.
    pub fn set_ball(&mut self, has_ball: bool) {
        self.tune_eye(|eye| {
            if eye.has_ball && !has_ball {
                // The lids stay as they are.
                (eye.is_socket, eye.depth) = (true, SOCKET);
            } else if has_ball && !eye.is_socket && eye.sunk == Eye::HOLE {
                eye.sunk = Eye::SUNK;
            }
            eye.has_ball = has_ball;
            eye.is_socket &= !has_ball;
        });
        self.eye_release();
    }

    /// Makes an opening without a ball round behind its lids, or straight, as one step to
    /// undo.
    pub fn set_socket(&mut self, is_socket: bool) {
        self.tune_eye(|eye| {
            if eye.is_socket != is_socket {
                (eye.sunk, eye.depth) = match is_socket {
                    true => (Eye::SUNK, SOCKET),
                    false => (Eye::HOLE, 1.0),
                };
            }
            eye.is_socket = is_socket;
        });
        self.eye_release();
    }

    /// Changes the color around the pupil and that of the rest of the ball. Finish with
    /// [`eye_release`](Self::eye_release).
    pub fn set_eye_colors(&mut self, [iris, white]: [[f32; 3]; 2]) {
        self.tune_eye(|eye| (eye.iris, eye.white) = (iris.into(), white.into()));
    }

    /// Gives the eye that was in hand last another pupil, as one step to undo.
    pub fn set_pupil(&mut self, pupil: Pupil) {
        self.tune_eye(|eye| eye.pupil = pupil);
        self.eye_release();
    }

    fn tune_eye(&mut self, change: impl FnOnce(&mut Eye)) {
        if !self.in_hand.has::<EyeGrab>() {
            let name = self.eye_in_hand.clone();
            if let Some(grab) = name.and_then(|name| self.hold_eye(&name)) {
                self.take_hold(grab);
            }
        }
        let Some(mut grab) = self.in_hand.take::<EyeGrab>() else {
            return;
        };
        change(&mut grab.eye);
        self.show_eye(&grab);
        self.take_hold(grab);
    }

    /// Takes an eye out of the creature. Returns false if there is none by that name, or if
    /// the creature's file inherits it.
    pub fn eye_delete(&mut self, name: &str) -> bool {
        if self.eye_named(name).is_none() {
            return false;
        }
        let before = self.body();
        let twin = self.other(name);
        if let Some(document) = &mut self.document {
            if !document.delete_eye(name) {
                document.cancel();
                return false;
            }
            if let Some(twin) = &twin {
                document.also(|document| document.delete_eye(twin));
            }
            document.release();
        }
        self.armature.remove_eye(name);
        if let Some(twin) = &twin {
            self.armature.remove_eye(twin);
        }
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
        self.repose();
        true
    }
}

/// How far a place on the skin is from the bone that an eye there looks out of.
fn depth_of(field: &Field, eye: &Eye, at: Vec3) -> f32 {
    let bone = field.part(&eye.home).map(|part| &part.posed);
    bone.map_or(0.0, |bone| {
        at.distance(bone.start().lerp(bone.end(), eye.along))
    })
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    #[test]
    fn eyes_open_in_pairs_and_move_together() {
        let folder = std::env::temp_dir().join(format!("flesh-eyes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let text = |studio: &Studio| studio.document.as_ref().unwrap().text();
        let bare = text(&studio);
        let (middle, radius) = studio.flesh().bounding_sphere();
        let mut camera = OrbitCamera::framing((middle, radius));
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let ray = |x: f32, y: f32| {
            let at = camera.locate(middle + Vec3::new(x, y, 0.7) * radius);
            camera.ray(at[0], at[1])
        };

        // Pressed near the middle, and pulled to the side.
        assert!(studio.eye_press(&camera, ray(0.02, 0.2)));
        assert_eq!(studio.armature.eyes().len(), 1);
        studio.eye_drag(camera.eye(), ray(0.4, 0.2));
        studio.eye_release();
        let eyes = |studio: &Studio| -> Vec<Vec3> {
            studio.flesh.eyes().iter().map(|eye| eye.center).collect()
        };
        let [a, b] = eyes(&studio)[..] else {
            panic!("{} eyes", eyes(&studio).len());
        };
        assert!(
            (a.x + b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3,
            "{a} {b}"
        );
        assert!(a.x.abs() > 0.2 * radius);
        // Small ones fit side by side where big ones are one. That one becomes two when it is
        // pulled to the side.
        studio.undo();
        assert!(studio.eye_press(&camera, ray(0.0, 0.2)));
        studio.eye_release();
        studio.set_eye_dial(0, 0.05 * radius);
        studio.eye_release();
        assert_eq!(studio.armature.eyes().len(), 1);
        let one = text(&studio);
        assert!(studio.eye_press(&camera, ray(0.0, 0.2)));
        studio.eye_drag(camera.eye(), ray(0.02, 0.2));
        assert_eq!(studio.armature.eyes().len(), 1);
        studio.eye_drag(camera.eye(), ray(0.08, 0.2));
        assert_eq!(studio.armature.eyes().len(), 2);
        assert!(studio.tuned_eye().is_some());
        studio.eye_drag(camera.eye(), ray(0.01, 0.2));
        assert_eq!(text(&studio), one);
        studio.eye_drag(camera.eye(), ray(0.08, 0.2));
        studio.eye_release();
        assert_eq!(studio.flesh.eyes().len(), 2);
        studio.undo();
        assert_eq!(text(&studio), one);
        // An empty one is held by its middle, however deep it is.
        assert!(studio.eye_press(&camera, ray(0.0, 0.2)));
        studio.eye_release();
        studio.set_ball(false);
        studio.set_eye_dial(8, 2.0);
        studio.eye_release();
        let deep = studio.armature.eyes()[0].depth;
        assert!(deep > 1.9, "{deep}");
        let name = studio.armature.eyes()[0].name.clone();
        let middle = ray(0.0, 0.2);
        assert_eq!(studio.eye_under(camera.eye(), middle), Some(name));
        assert!(!studio.is_on_edge(camera.eye(), middle));
        while text(&studio) != one {
            studio.undo();
        }
        studio.undo();
        studio.undo();
        assert_eq!(text(&studio), bare);
        assert!(studio.eye_press(&camera, ray(0.4, 0.2)));
        studio.eye_release();
        let pair = text(&studio);
        let a = eyes(&studio)[0];

        // The one on the other side takes this one along.
        assert!(studio.eye_press(&camera, ray(-0.4, 0.2)));
        studio.eye_drag(camera.eye(), ray(-0.4, 0.4));
        studio.eye_wheel(1.2);
        studio.eye_release();
        let [c, d] = eyes(&studio)[..] else {
            panic!("an eye got lost");
        };
        assert!(c.y > a.y + 0.05 * radius && (c.y - d.y).abs() < 1e-3);
        studio.set_eye_dial(1, 0.3);
        studio.eye_release();
        studio.set_pupil(Pupil::Slit);
        assert!(studio.armature.eyes().iter().all(|eye| eye.open == 0.3));

        // Pose pulls the lids open and shut, on both sides.
        let shape = text(&studio);
        let eye = studio.flesh.eyes()[0].center;
        let size = studio.flesh.eyes()[0].size;
        let lid = |up: f32| {
            let at = camera.locate(eye + Vec3::Y * (0.8 * size + up));
            camera.ray(at[0], at[1])
        };
        assert!(studio.face_press(&camera, lid(0.0)));
        studio.face_drag(camera.eye(), lid(0.1 * radius));
        studio.face_release();
        let lids = |studio: &Studio| -> Vec<f32> {
            studio
                .flesh
                .eyes()
                .iter()
                .map(|eye| eye.lids[0].open)
                .collect()
        };
        let [a, b] = lids(&studio)[..] else {
            panic!("an eye got lost");
        };
        assert!(a > 0.4 && a == b, "{a} {b}");
        assert_eq!(text(&studio), shape);
        studio.undo();
        assert_eq!(lids(&studio), [0.3, 0.3]);
        // They blink now and then.
        assert!(studio.can_play());
        let blinks = (0..100).map(|i| {
            studio.play(0.0, 0.05 * i as f32);
            lids(&studio)[0]
        });
        let blinks: Vec<_> = blinks.collect();
        assert!(blinks.iter().any(|open| *open < 0.1));
        assert!(blinks.iter().filter(|open| **open == 0.3).count() > 80);
        studio.stop_playing();

        // From the side, the edge of a lid comes away from the face, and the other one stays.
        let mut aside = camera;
        aside.yaw = 1.2;
        let posed = studio.flesh.eyes().iter();
        let far = posed.max_by(|a, b| a.center.x.total_cmp(&b.center.x));
        let eye = far.unwrap().clone();
        let edge = |out: f32| {
            let p = eye.lid(Vec2::Y, 1.5) + eye.turn * Vec3::Z * (out * eye.size);
            let at = aside.locate(p);
            aside.ray(at[0], at[1])
        };
        let shape = text(&studio);
        assert!(studio.eye_press(&aside, edge(0.0)));
        studio.eye_drag(aside.eye(), edge(0.3));
        studio.eye_release();
        for own in studio.armature.eyes() {
            assert!((own.lift[2] - 0.3).abs() < 0.03, "{:?}", own.lift);
            assert!(own.lift[1] > 0.1 && own.lift[0] == 0.0 && own.lift[6] == 0.0);
        }
        // Without the ball there is a socket, and the lids stay.
        studio.set_ball(false);
        assert!(
            studio
                .flesh
                .eyes()
                .iter()
                .all(|eye| eye.is_round && !eye.has_ball)
        );
        assert!(studio.tuned_eye().unwrap().lift[2] > 0.2);
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.eyes(), studio.armature.eyes());
        studio.undo();
        studio.undo();
        assert_eq!(text(&studio), shape);

        // It is all in the file.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.eyes(), studio.armature.eyes());
        let name = studio.armature.eyes()[0].name.clone();
        assert!(studio.eye_delete(&name));
        assert_eq!(text(&studio), bare);
        for _ in 0..4 {
            studio.undo();
        }
        assert_eq!(text(&studio), pair);
        studio.undo();
        assert_eq!(text(&studio), bare);
        assert!(studio.flesh.eyes().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
