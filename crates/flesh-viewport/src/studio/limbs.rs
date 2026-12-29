//! Sliding whole limbs over the body.

use std::sync::Arc;

use flesh_creature::Slide;
use flesh_kernel::{Armature, Field, JointId, Pose, Quat, Scar, Vec3, mirrored, mirrored_turn};

use super::{
    Body, Studio, own_points,
    select::{SHAKE, length, minus, plus},
    solid_gizmo::SolidGrab,
    whole_limb::LimbWork,
};
use crate::OrbitCamera;

/// A limb in the hand, by its first joint.
pub(super) struct LimbGrab {
    pub(super) limb: Arc<str>,
    before: Body,
    pose: Pose,
    strokes: Vec<Vec<Scar>>,
    /// The scars in pieces, cut where they leave the limb.
    pieces: Vec<Vec<Piece>>,
    /// The creature's file when it was grabbed.
    text: String,
    /// The body without the limb, and without plates.
    pub(super) skin: Field,
    /// Where the limb comes out of the resting skin, and how it lies now.
    pub(super) start: Vec3,
    pub(super) lay: Lay,
    /// Where it sits in the flesh, if all of it is solid.
    pub(super) seat: Option<Seat>,
    /// What a drag does to it.
    pub(super) work: LimbWork,
    pub(super) from: [f32; 2],
    /// From the pointer to where the limb comes out.
    hold: [f32; 2],
    has_moved: bool,
}

/// How a limb lies, next to where it was when it was grabbed.
#[derive(Clone, Copy)]
pub(super) struct Lay {
    /// Where it comes out of the resting skin.
    pub(super) at: Vec3,
    /// How far it is pulled out of there, in meters.
    pub(super) lift: f32,
    pub(super) turn: Quat,
    /// How much bigger all of it is, and how much longer the limb itself on top of that.
    pub(super) size: f32,
    pub(super) length: f32,
    /// Where it goes on top of that, at rest.
    pub(super) shift: Vec3,
}

impl Lay {
    fn to(&self, skin: &Field) -> Vec3 {
        self.at + skin.normal_at_rest(self.at) * self.lift + self.shift
    }
}

/// How a solid limb sits in the flesh, at rest.
#[derive(Clone, Copy)]
pub(super) struct Seat {
    /// Its first joint and its tip.
    pub(super) root: Vec3,
    pub(super) tip: Vec3,
    /// How thick it is at the root.
    pub(super) radius: f32,
    /// How far the root is outside of the flesh. It is less than 0 inside.
    depth: f32,
}

impl Seat {
    /// How far the root can come out of the flesh before it lies bare.
    fn highest(&self) -> f32 {
        self.depth.max(-SEATED * self.radius)
    }

    /// How far to go from a place that way until the root is as deep as before, or as deep as
    /// the flesh is there. Less than 0 is back.
    fn sink(&self, skin: &Field, root: Vec3, way: Vec3) -> f32 {
        let missing = |far: f32| skin.body_at_rest(root + way * far) - self.depth;
        let first = missing(0.0);
        let step = 0.1 * self.radius.max(1e-6) * if first < 0.0 { -1.0 } else { 1.0 };
        let mut best = (first.abs(), 0.0);
        for i in 1..=40 {
            let far = step * i as f32;
            let now = missing(far);
            if (now < 0.0) != (first < 0.0) {
                // Right between the last two.
                let before = missing(far - step);
                return far - step * now / (now - before);
            }
            if now.abs() < best.0 {
                best = (now.abs(), far);
            }
        }
        best.1
    }

    /// How much thicker it can get and still sit in the flesh where it is.
    pub(super) fn most(&self) -> f32 {
        (-self.depth / (SEATED * self.radius).max(1e-6)).max(1.0)
    }

    /// The size nearest to this one that the flesh can hold, and how much deeper it has to sit.
    pub(super) fn sized(&self, skin: &Field, size: f32) -> (f32, Vec3) {
        if size <= self.most() {
            return (size, Vec3::ZERO);
        }
        const STEPS: usize = 24;
        let way = -skin.normal_at_rest(self.root);
        let mut best = (self.most(), Vec3::ZERO);
        for i in 1..=STEPS {
            let shift = way * (size * self.radius * i as f32 / STEPS as f32);
            let depth = skin.body_at_rest(self.root + shift);
            let most = -depth / (SEATED * self.radius).max(1e-6);
            if most > best.0 {
                best = (most, shift);
            }
            if most >= size {
                return (size, shift);
            }
        }
        best
    }

    /// Pushes or pulls it along its own length, as far as its root stays in the flesh and its
    /// tip out of it.
    pub(super) fn along(&self, skin: &Field, far: f32) -> Vec3 {
        let axis = self.tip - self.root;
        let way = axis.normalize_or_zero();
        // Pushed too far, it would come out on the other side.
        let is_seated = |far: f32| {
            let [root, tip] = [self.root, self.tip].map(|p| skin.body_at_rest(p + way * far));
            root <= self.highest() && tip > 0.2 * self.radius
        };
        let far = far.max(-DEEPEST * axis.length());
        const STEPS: usize = 32;
        let mut steps = (1..=STEPS).map(|i| far * i as f32 / STEPS as f32);
        let Some(mut high) = steps.find(|far| !is_seated(*far)) else {
            return way * far;
        };
        let mut low = high - far / STEPS as f32;
        for _ in 0..8 {
            let middle = 0.5 * (low + high);
            if is_seated(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        way * low
    }
}

/// How deep the root of a solid limb stays in the flesh, for its radius, and how much of its
/// length can be pushed in.
const SEATED: f32 = 0.2;
const DEEPEST: f32 = 0.7;

/// A piece of a scar that is all on one side of where a limb starts.
enum Piece {
    /// It keeps its place on what it is on.
    Stays(Scar),
    /// It goes with the limb, or with its twin. These are its points at rest.
    Moves {
        width: f32,
        points: Vec<Vec3>,
        is_twin: bool,
    },
}

impl Studio {
    /// Whether a joint starts a limb that slides over the body when that joint is pulled. One
    /// that is locked to what it is on takes that along instead.
    pub fn starts_limb(&self, handle: usize) -> bool {
        let joint = self.handles[handle].joint;
        let host = self.armature.parent_of(joint);
        self.is_start(joint) && host.is_some_and(|host| !self.armature.is_locked(host))
    }

    /// Whether a joint starts a limb that can be picked and moved as a whole. A lock is about
    /// posing, so it does not matter here. The joint has no handle if it is right on another.
    pub(super) fn is_start(&self, joint: JointId) -> bool {
        self.document.is_some()
            && self.armature.parent_of(joint).is_some()
            && self.armature.name(joint).ends_with(".0")
    }

    /// Takes hold of a limb by its first joint. Returns false if it is not one.
    pub fn limb_press(&mut self, handle: usize, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        self.starts_limb(handle) && self.limb_press_at(self.handles[handle].joint, camera, at)
    }

    pub(super) fn limb_press_at(
        &mut self,
        first: JointId,
        camera: &OrbitCamera,
        at: [f32; 2],
    ) -> bool {
        let Some(mut grab) = self.hold_limb(first, at) else {
            return false;
        };
        let place = grab.skin.in_pose(grab.start);
        grab.hold = minus(camera.locate(place), at);
        self.take_hold(grab);
        true
    }

    /// The body without a limb, and without plates.
    pub(super) fn skin_without(&self, first: JointId) -> Option<Field> {
        let mut rest = self.armature.clone();
        if !rest.remove(first) {
            return None;
        }
        let pose = self.pose.carried(&self.armature, &rest);
        // What is solid is no skin, so a limb on something solid would land on the nearest
        // flesh, however far away that is. For such a limb, all of it counts as flesh.
        let hosts = self.armature.bone_under(first);
        let is_on_solid = |host: JointId| self.armature.is_solid(host);
        if hosts.into_iter().flatten().any(is_on_solid) {
            let joints = rest.joints(&pose).into_iter().map(|(joint, _)| joint);
            for joint in joints.collect::<Vec<_>>() {
                if rest.is_solid(joint)
                    && let Some(bone) = rest.bone(joint)
                {
                    rest.set_solid(joint, 0.0, bone.form);
                }
            }
        }
        Some(rest.compile_posed(&pose).ok()?.bare())
    }

    pub(super) fn hold_limb(&self, first: JointId, at: [f32; 2]) -> Option<LimbGrab> {
        if !self.is_start(first) {
            return None;
        }
        let text = self.document.as_ref()?.text();
        let skin = self.skin_without(first)?;
        // A solid one goes by its root, however far it lies along the skin before it is out.
        let start = match self.solid_ends(first) {
            Some([root, _]) => skin.settle_at_rest(root),
            None => self.way_out(first, &skin),
        };
        let limb = self.armature.name(first);
        let pieces = self.scars_in_pieces(limb)?;
        let seat = self.solid_ends(first).map(|[root, tip]| Seat {
            root,
            tip,
            radius: self.armature.joint_at_rest(first).radius,
            depth: skin.body_at_rest(root),
        });
        Some(LimbGrab {
            limb: limb.into(),
            before: self.body(),
            pose: self.pose.clone(),
            strokes: self.strokes.clone(),
            pieces,
            text,
            start,
            lay: Lay {
                at: start,
                lift: 0.0,
                turn: Quat::IDENTITY,
                size: 1.0,
                length: 1.0,
                shift: Vec3::ZERO,
            },
            seat,
            work: LimbWork::Follow,
            from: at,
            hold: [0.0; 2],
            has_moved: false,
            skin,
        })
    }

    /// Cuts the scars where they cross onto a limb or its twin.
    fn scars_in_pieces(&self, limb: &str) -> Option<Vec<Vec<Piece>>> {
        let flesh = self.armature.compile().ok()?;
        let twin = self.other(limb);
        // `None` for what stays, or else whether it is on the twin.
        let side = |bone: &str| {
            if hangs_from(&self.armature, bone, limb) {
                return Some(false);
            }
            let twin = twin.as_deref()?;
            hangs_from(&self.armature, bone, twin).then_some(true)
        };
        let cut = |scar: &Scar| {
            // Sculpting is held by the bones of the limb, which take it along.
            if scar.brush().is_some() {
                return vec![Piece::Stays(scar.clone())];
            }
            let sides = scar.points().iter().map(|anchors| {
                let most = anchors.iter().max_by(|a, b| a.weight.total_cmp(&b.weight));
                most.and_then(|anchor| side(&anchor.bone))
            });
            let sides: Vec<_> = sides.collect();
            let strand = scar.strand(&flesh);
            if strand.points().len() != sides.len() || sides.iter().all(Option::is_none) {
                return vec![Piece::Stays(scar.clone())];
            }
            let mut points = strand.points().iter().map(|point| point.position);
            let runs = sides.chunk_by(|a, b| a == b).filter_map(|run| {
                let points: Vec<Vec3> = points.by_ref().take(run.len()).collect();
                if points.len() < 2 {
                    return None;
                }
                Some(match run[0] {
                    Some(is_twin) => Piece::Moves {
                        width: scar.width(),
                        points,
                        is_twin,
                    },
                    None => Piece::Stays(laid(&flesh, scar.width(), points)),
                })
            });
            runs.collect()
        };
        let strokes = self.strokes.iter();
        Some(
            strokes
                .map(|stroke| stroke.iter().flat_map(&cut).collect())
                .collect(),
        )
    }

    /// Where a limb comes out of the rest of the body, on the resting skin.
    pub(super) fn way_out(&self, first: JointId, skin: &Field) -> Vec3 {
        let name = self.armature.name(first);
        let limb = name.strip_suffix(".0").unwrap_or(name);
        let points = (0..).map_while(|i| {
            let joint = self.armature.find(&format!("{limb}.{i}"))?;
            Some(self.armature.joint_at_rest(joint).position)
        });
        let points: Vec<Vec3> = points.collect();
        const STEPS: usize = 16;
        let along = points.windows(2).flat_map(|bone| {
            let [a, b] = [bone[0], bone[1]];
            (0..=STEPS).map(move |i| a.lerp(b, i as f32 / STEPS as f32))
        });
        let out = along.into_iter().find(|p| skin.body_at_rest(*p) > 0.0);
        let first = self.armature.joint_at_rest(first).position;
        skin.settle_at_rest(out.unwrap_or(first))
    }

    /// Slides the limb to the pointer, or does what its gizmo is held for. Returns false if none is in hand.
    pub fn limb_drag(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        if self.solid_drag(camera, at) {
            return true;
        }
        let Some(mut grab) = self.in_hand.take::<LimbGrab>() else {
            return false;
        };
        grab.has_moved |= length(minus(at, grab.from)) > SHAKE;
        let [x, y] = plus(at, grab.hold);
        if grab.has_moved && !matches!(grab.work, LimbWork::Follow) {
            self.work_limb(&mut grab, at);
        } else if grab.has_moved {
            // Limbs come out right at the edge of what the camera sees, so with the pointer
            // off the body, this follows the edge.
            let hit = grab.skin.closest_on_ray(camera.eye(), camera.ray(x, y));
            self.slide_limb(&mut grab, hit);
        }
        self.take_hold(grab);
        true
    }

    fn slide_limb(&mut self, grab: &mut LimbGrab, hit: Vec3) {
        let to = grab.skin.at_rest(hit);
        let turn = grab.lay.turn;
        self.walk_limb(grab, grab.lay.at, to, turn);
    }

    /// Slides the limb over the resting skin from one place, with how it is turned there,
    /// to another.
    pub(super) fn walk_limb(&mut self, grab: &mut LimbGrab, from: Vec3, to: Vec3, turn: Quat) {
        let before = &grab.before.armature;
        let skin = &grab.skin;
        let mut to = to;
        let limb = before.find(&grab.limb);
        let stays = self.mirror && limb.is_some_and(|limb| before.is_in_middle(limb));
        if stays {
            to.x = before.middle();
            to = skin.settle_at_rest(to);
        }
        let outs = [from, to].map(|p| skin.normal_at_rest(p));
        let turn = (Quat::from_rotation_arc(outs[0], outs[1]) * turn).normalize();
        let mut lay = Lay {
            at: to,
            turn,
            shift: Vec3::ZERO,
            ..grab.lay
        };
        if let Some(seat) = grab.seat {
            // The flesh is thicker in one place than in another, and the root goes just as
            // deep everywhere.
            let out = skin.normal_at_rest(to);
            let root = lay.to(skin) + turn * (seat.root - grab.start);
            lay.shift -= out * seat.sink(skin, root, -out);
        }
        self.lay_limb(grab, lay);
    }

    /// Puts the limb somewhere. It stays where it was put last if it cannot be there.
    pub(super) fn lay_limb(&mut self, grab: &mut LimbGrab, lay: Lay) {
        let lay = self.fitted(grab, lay);
        if !self.lay_in_file(grab, lay, false) {
            return;
        }
        let before = &grab.before.armature;
        let Some(document) = &mut self.document else {
            return;
        };
        let built = document.build();
        let points = own_points(&built);
        let Some(armature) = built.armature else {
            return;
        };
        let turn = (&*grab.limb, grab.lay.turn);
        self.pose = self.turned_pose(before, &grab.pose, &armature, &[turn]);
        if grab.pieces.iter().flatten().any(Piece::moves)
            && let Ok(flesh) = armature.compile()
        {
            let root = |name: &str| Some(before.joint_at_rest(before.find(name)?).position);
            let root = root(&grab.limb).unwrap_or(grab.start);
            let lay = |piece: &Piece| piece.lay(&flesh, grab, root);
            let strokes = grab.pieces.iter();
            self.strokes = strokes
                .map(|stroke| stroke.iter().map(lay).collect())
                .collect();
        }
        self.set_body(Body { armature, points });
        self.repose();
    }

    /// The pose from before, with the bends of each of these limbs turned along with it.
    pub(super) fn turned_pose(
        &self,
        before: &Armature,
        pose: &Pose,
        after: &Armature,
        limbs: &[(&str, Quat)],
    ) -> Pose {
        let mut pose = pose.carried(before, after);
        for (limb, turn) in limbs {
            let twin = self.other(limb);
            for (joint, _) in after.joints(&Pose::default()) {
                let name = after.name(joint);
                let turn = if hangs_from(after, name, limb) {
                    *turn
                } else if twin
                    .as_deref()
                    .is_some_and(|twin| hangs_from(after, name, twin))
                {
                    mirrored_turn(*turn)
                } else {
                    continue;
                };
                let bend = pose.rotation(joint);
                pose.bend(joint, (turn * bend * turn.inverse()).normalize());
            }
        }
        pose
    }

    /// The closest to a lay that the limb has room for.
    pub(super) fn fitted(&self, grab: &LimbGrab, mut lay: Lay) -> Lay {
        let before = &grab.before.armature;
        let skin = &grab.skin;
        let limb = before.find(&grab.limb);
        if self.mirror && limb.is_some_and(|limb| before.is_in_middle(limb)) {
            // It only nods, and does not lean to a side.
            lay.turn = Quat::from_xyzw(lay.turn.x, 0.0, 0.0, lay.turn.w).normalize();
            lay.shift.x = 0.0;
        }
        if let Some(seat) = grab.seat.filter(|_| lay.at == grab.start) {
            // It turns in its socket, and not around the skin over that.
            let arm = seat.root - grab.start;
            lay.shift += arm - lay.turn * arm;
        }
        if let Some(seat) = grab.seat {
            // It waits where it was last until there is a place for it.
            let has_room = |lay: &Lay| {
                let to = lay.to(skin);
                let root = to + lay.turn * (seat.root - grab.start);
                let tip = root + lay.turn * (seat.tip - seat.root) * lay.size * lay.length;
                let highest = seat.depth.max(-0.5 * SEATED * seat.radius * lay.size);
                skin.body_at_rest(root) <= highest + 1e-5
                    && skin.body_at_rest(tip) > 0.1 * seat.radius
            };
            if !has_room(&lay) && has_room(&grab.lay) {
                lay = grab.lay;
            }
        }
        lay
    }

    /// Lays a limb and its twin in the file, or leaves them the way they lay last if they
    /// can't go there. Returns false if there is no place for that either. `too` is for one
    /// more limb of the same drag.
    pub(super) fn lay_in_file(&mut self, grab: &mut LimbGrab, lay: Lay, too: bool) -> bool {
        let before = &grab.before.armature;
        let skin = &grab.skin;
        let twin = self.other(&grab.limb);
        // What only turns or grows stays on the bone that it is on.
        let seat_at = |at: Vec3| match at == grab.start {
            true => Some((None, 0.0)),
            false => seat_of_limb(before, skin, &grab.limb, at),
        };
        let Some(document) = &mut self.document else {
            return false;
        };
        let Some((mut home, mut along)) = seat_at(lay.at) else {
            return false;
        };
        let slide = |lay: Lay, home: Option<&str>, along: f32| {
            let slide = Slide {
                limb: &grab.limb,
                home,
                along,
                from: grab.start,
                to: lay.to(skin),
                turn: lay.turn,
                size: lay.size,
                length: lay.length,
            };
            match too {
                true => document.also(|document| document.slide(&slide)),
                false => document.slide(&slide),
            }
        };
        let mut slide = slide;
        if slide(lay, home.as_deref(), along) {
            grab.lay = lay;
        } else {
            let Some(last) = seat_at(grab.lay.at) else {
                return false;
            };
            (home, along) = last;
            slide(grab.lay, home.as_deref(), along);
        }
        if let Some(twin) = &twin {
            // What is in the middle is its own twin.
            let home = home.map(|home| before.twin(&home).unwrap_or(home));
            let slide = Slide {
                limb: twin,
                home: home.as_deref(),
                along,
                from: mirrored(grab.start),
                to: mirrored(grab.lay.to(skin)),
                turn: mirrored_turn(grab.lay.turn),
                size: grab.lay.size,
                length: grab.lay.length,
            };
            document.also(|document| document.slide(&slide));
        }
        true
    }

    /// Lets go. Returns false if no limb was in hand.
    pub fn limb_release(&mut self) -> bool {
        if self.in_hand.take::<SolidGrab>().is_some() {
            self.drop_joint();
            return true;
        }
        let Some(grab) = self.in_hand.take::<LimbGrab>() else {
            return false;
        };
        if let Some(document) = &mut self.document {
            let has_changed = document.text() != grab.text;
            let is_rounded = document.release();
            if has_changed {
                self.remember_bones(grab.before, grab.pose, grab.strokes);
            }
            if is_rounded {
                self.rebuild();
            }
        }
        true
    }
}

impl Piece {
    fn moves(&self) -> bool {
        matches!(self, Self::Moves { .. })
    }

    /// The piece on the body with the limb where it is now.
    fn lay(&self, flesh: &Field, grab: &LimbGrab, root: Vec3) -> Scar {
        match self {
            Self::Stays(scar) => scar.clone(),
            Self::Moves {
                width,
                points,
                is_twin,
            } => {
                let lay = &grab.lay;
                let to = lay.to(&grab.skin);
                let moved = |p: Vec3| {
                    let grown = root + lay.size * lay.length * (p - root);
                    to + lay.turn * (grown - grab.start)
                };
                let points = points.iter().map(|p| match is_twin {
                    true => mirrored(moved(mirrored(*p))),
                    false => moved(*p),
                });
                laid(flesh, *width, points)
            }
        }
    }
}

fn laid(flesh: &Field, width: f32, points: impl IntoIterator<Item = Vec3>) -> Scar {
    let mut scar = Scar::new(width);
    for point in points {
        scar.push(flesh, point);
    }
    scar
}

/// Whether a joint is a limb's first, or hangs from it.
pub(super) fn hangs_from(body: &Armature, joint: &str, limb: &str) -> bool {
    let Some(limb) = body.find(limb) else {
        return false;
    };
    std::iter::successors(body.find(joint), |joint| body.parent_of(*joint))
        .any(|joint| joint == limb)
}

/// The bone that a place on the skin belongs to, and how far along it is.
pub(super) fn seat(body: &Armature, skin: &Field, at: Vec3) -> Option<(Arc<str>, f32)> {
    let home = skin.bone_at_rest(at);
    let bone = skin.part(&home);
    let along = bone.map_or(0.0, |bone| bone.rest.coords(at).t.clamp(0.0, 1.0));
    if !home.ends_with(".0") {
        return Some((home, along));
    }
    // This bone only joins another limb to the body. Two limbs that start side by side
    // should not hang on each other.
    let parent = body.parent_of(body.find(&home)?);
    let parent = parent.unwrap_or(Armature::ROOT);
    Some((body.name(parent).into(), 1.0))
}

/// What a limb hangs on from now, and how far along. `None` if it is what it was on.
fn seat_of_limb(
    body: &Armature,
    skin: &Field,
    limb: &str,
    at: Vec3,
) -> Option<(Option<Arc<str>>, f32)> {
    let (home, along) = seat(body, skin, at)?;
    // In the palm of a hand, a finger goes on hanging on what all of them hang on. It would
    // go away with its neighbor otherwise.
    let parent = |name: &str| body.parent_of(body.find(name)?);
    let host = parent(limb);
    let mut hooks = body
        .webs()
        .iter()
        .flat_map(|web| web.sides.iter().flatten());
    let is_palm = home.ends_with(".1")
        && host.is_some()
        && body.parent_of(parent(&home)?) == host
        && hooks.any(|hook| hook.home == home);
    Some(((!is_palm).then_some(home), along))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flesh_creature::Document;

    const BEAST: &str = "creature beast { anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
            radius = 0.12
        }
        bone arm_left {
            parent = body.points[1.5]
            points = [(0.1, 0, 0), (0.3, 0, 0), (0.5, 0, 0)]
            radius = 0.04
        }
        bone arm_right {
            parent = body.points[1.5]
            points = [(-0.1, 0, 0), (-0.3, 0, 0), (-0.5, 0, 0)]
            radius = 0.04
        }
    } }";

    fn place(studio: &Studio, name: &str) -> Vec3 {
        studio.handles[studio.handle_named(name).unwrap()].position
    }

    #[test]
    fn an_arm_slides_down_and_around_and_its_twin_does_too() {
        let file = format!("flesh-limbs-{}.flesh", std::process::id());
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, BEAST).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.6, 0.0);
        let elbow = studio.armature.find("arm_left.1").unwrap();
        studio.pose.bend(elbow, Quat::from_rotation_z(0.5));
        studio.repose();

        let names = ["arm_left.0", "arm_left.1", "arm_left.2"];
        let old = names.map(|name| place(&studio, name));
        let press = |studio: &mut Studio| {
            let handle = studio.handle_named("arm_left.0").unwrap();
            let at = camera.locate(studio.handles[handle].position);
            assert!(studio.limb_press(handle, &camera, at));
            at
        };
        // A click changes nothing.
        press(&mut studio);
        assert!(studio.limb_release() && !studio.can_undo());

        // One scar on the arm, and one from the body onto it.
        let flesh = studio.armature.compile().unwrap();
        let scar = |from: Vec3, to: Vec3| {
            let points = (0..=10).map(|i| from.lerp(to, i as f32 / 10.0));
            laid(&flesh, 0.02, points)
        };
        studio.strokes = vec![vec![
            scar(Vec3::new(0.2, 0.6, 0.04), Vec3::new(0.3, 0.6, 0.04)),
            scar(Vec3::new(0.0, 0.6, 0.12), Vec3::new(0.25, 0.6, 0.04)),
        ]];
        let length = |scar: &Scar, flesh: &Field| -> f32 {
            let strand = scar.strand(flesh);
            let links = strand.points().windows(2);
            links.map(|l| l[0].position.distance(l[1].position)).sum()
        };
        let old_scars: f32 = studio.strokes[0].iter().map(|s| length(s, &flesh)).sum();

        // To the front of the body, and lower.
        let from = press(&mut studio);
        let to = camera.locate(Vec3::new(0.0, 0.3, 0.12));
        let start = camera.locate(Vec3::new(0.12, 0.6, 0.0));
        for i in 1..=20 {
            let by = minus(to, start).map(|side| side * i as f32 / 20.0);
            assert!(studio.limb_drag(&camera, plus(from, by)));
        }
        assert!(studio.limb_release());
        let now = names.map(|name| place(&studio, name));
        assert!(now[1].distance(Vec3::new(0.0, 0.3, 0.3)) < 0.02, "{now:?}");
        // Still as long, and still bent.
        for (a, b) in [(0, 1), (1, 2), (0, 2)] {
            let long = [old, now].map(|places| places[a].distance(places[b]));
            assert!((long[0] - long[1]).abs() < 2e-3, "{long:?}");
        }
        // The scar that crossed over is in two, and none is pulled long.
        let flesh = studio.armature.compile().unwrap();
        assert_eq!(studio.strokes[0].len(), 3);
        let scars: f32 = studio.strokes[0].iter().map(|s| length(s, &flesh)).sum();
        assert!(scars < old_scars * 1.05, "{scars} from {old_scars}");
        let twin = place(&studio, "arm_right.1");
        assert!(twin.distance(mirrored(now[1])) < 2e-3);
        studio.undo();
        assert_eq!(studio.strokes[0].len(), 2);
        for (name, old) in names.iter().zip(old) {
            assert!(place(&studio, name).distance(old) < 1e-4);
        }
        // Only the scars are left to undo.
        studio.undo();
        assert!(!studio.can_undo());
        let body = studio.handle_named("body.0").unwrap();
        assert!(!studio.limb_press(body, &camera, from));
    }

    #[test]
    fn an_arm_follows_the_edge_of_the_body() {
        let file = format!("flesh-limb-edge-{}.flesh", std::process::id());
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, BEAST).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let handle = studio.handle_named("arm_left.0").unwrap();
        let old = studio.handles[handle].position;
        let from = camera.locate(old);
        assert!(studio.limb_press(handle, &camera, from));
        // Down, and well outside of the body.
        let to = camera.locate(old + Vec3::new(0.1, -0.3, 0.0));
        assert!(studio.limb_drag(&camera, to));
        assert!(studio.limb_release());
        let now = place(&studio, "arm_left.0");
        assert!((old.y - now.y - 0.3).abs() < 0.03, "{old} {now}");
    }
}
