//! Making bodies wide, flat, deep or narrow by pulling on their skin.

use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
};

use flesh_creature::{Document, Shape};
use flesh_kernel::{
    Armature, Contour, Eye, Follow, Head, HeadSpot, JointId, Pose, PosedHead, Quat, TaperedCapsule,
    Tug, Vec3, twin_name,
};

use crate::muscles::{GONE, LARGEST};
use crate::{Dial, OrbitCamera, Studio};

/// How far the pointer has to go before it is clear which way it pulls, relative to the
/// thickness of the body there.
const START: f32 = 0.04;
/// How much the way the skin faces counts, beside the way it is pulled. The lower, the
/// more.
const ANY_SIDE: f32 = 0.15;
/// A direction that is seen from closer to its end than this cannot be pulled along.
pub(crate) const LEAST_SEEN: f32 = 0.25;
/// The skin of a head that is turned away from the camera by less than this faces it. Which way
/// it leans is hard to see then, and a pull along that would go in as often as out.
pub(crate) const FACING: f32 = 0.5;
/// The most that a body can be wider than deep, or deeper than wide.
const FLATTEST: f32 = 5.0;
/// This close to round counts as round, so that it is easy to find again.
const ROUND: f32 = 0.04;
/// The thinnest and thickest that a body gets, in meters.
const THICKNESS: [f32; 2] = [0.001, 2.0];

/// How far around a pull on a head reaches at first, relative to the length of that, and
/// the least and the most that it does.
pub(crate) const PINCH: f32 = 0.13;
const PINCHES: [f32; 2] = [0.03, 0.4];

/// The side of a body in the hand.
pub(crate) struct Molding {
    /// Where the pointer took hold, and the way the camera faced.
    hit: Vec3,
    facing: Vec3,
    /// The bone under it, and the place on that bone.
    bone: TaperedCapsule,
    along: Vec3,
    /// Whether the body grows all around there. A ball has no direction to be wide in, and
    /// muscles on a bone go by how thick the limb is, and not by how wide it is for its
    /// depth.
    is_round: bool,
    /// The muscle on the bone, which swells with the joints around it.
    muscle: Option<Swelling>,
    /// The points around it and how much each goes along.
    spot: Vec<(JointId, f32)>,
    /// Known once it has been pulled a little.
    way: Option<Way>,
}

/// The muscle of a bone, and how much a pull at the skin in hand is up to it.
#[derive(Clone, Copy)]
struct Swelling {
    belly: JointId,
    /// The far end of the bone.
    end: JointId,
    /// How far along the bone it is thickest.
    at: f32,
    share: f32,
}

/// How big a muscle is.
#[derive(Clone, Copy)]
pub(crate) struct Muscle {
    belly: JointId,
    end: JointId,
    radius: f32,
    /// Relative to the limb.
    size: f32,
}

/// The skin of a head in the hand.
pub(crate) struct Pinch {
    hit: Vec3,
    facing: Vec3,
    /// Which way a pull makes the head bigger there, as seen from the camera. It is as long
    /// as a unit of that looks.
    seen: Vec3,
    /// Whether the skin there faces the camera.
    faces: bool,
    /// The head on this side, as it was.
    head: Head,
    /// How far around the pull reaches, relative to the length of the head.
    size: f32,
    spot: HeadSpot,
    /// How many times further out than the skin of the head it is, if a neck covers that.
    covered: f32,
    /// The back (0) or the nose (1), if it was taken hold of there.
    end: Option<usize>,
    /// The end that it is near, and how the way out of that looks, until it is clear whether
    /// the pull goes along there.
    near_end: Option<(usize, Vec3)>,
    /// How straight the pull has to go along there, as the cosine of the angle.
    straight: f32,
    length: f32,
    /// What other limbs have under the skin of the head.
    under: Vec<Under>,
    /// How far the end of its bone stuck out beside it.
    bared: Vec<f32>,
    /// The way along the head where it was taken hold of, and the way around it.
    ways: [Vec3; 2],
}

impl Pinch {
    /// How far along the head and around it something goes that moves by `by` in the world.
    fn slide(&self, by: Vec3) -> [f32; 2] {
        let [along, around] = self.ways.map(|way| by.dot(way));
        let girth = PI * self.spot.away.max(0.05 * self.length);
        [along / self.length, around / girth]
    }
}

/// The skin of a limb, and where it is under that of a head.
struct Under {
    limb: String,
    contour: Arc<Contour>,
    spots: Vec<Buried>,
}

/// One number of a skin under a head.
struct Buried {
    index: usize,
    /// On the bone, the way out from there, and how far out the skin is.
    on: Vec3,
    out: Vec3,
    away: f32,
    depth: f32,
    /// How firmly it stays there, from 0 to 1.
    hold: f32,
    /// How much less far out it gets for that at most.
    most: f32,
}

/// From 0 to 1 without a kink at either end.
fn eased(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

impl Under {
    /// The skin once it is as far under the head as before, or `None` if it still is.
    fn covered(&self, head: &PosedHead) -> Option<Arc<Contour>> {
        let deepest = DEEP_ENOUGH * head.posed.length;
        let mut less = vec![0.0; self.contour.numbers().len()];
        for spot in &self.spots {
            let depth = spot.depth.min(deepest);
            let is_under = |away: f32| head.distance(spot.on + spot.out * away).value <= -depth;
            if is_under(spot.away) {
                continue;
            }
            let (mut low, mut high) = (0.0, spot.away);
            for _ in 0..12 {
                let middle = 0.5 * (low + high);
                match is_under(middle) {
                    true => low = middle,
                    false => high = middle,
                }
            }
            // Where the head went away altogether, the neck shows instead.
            let drop = 1.0 - low / spot.away;
            let fits = 1.0 - eased((2.0 * drop / spot.most - 1.0).clamp(0.0, 1.0));
            less[spot.index] = -self.contour.numbers()[spot.index] * drop * fits * spot.hold;
        }
        let is_less = less.iter().any(|less| *less < 0.0);
        is_less.then(|| self.contour.with(|i| less[i])).flatten()
    }
}

/// This much of the head at each end comes along when it is pulled straight that way.
const NEAR_END: f32 = 0.35;
/// How straight, as the cosine of the angle.
const STRAIGHT: f32 = 0.85;
/// The same where the skin slants toward the end.
const SLANTS: f32 = 0.7;
/// How much of the head at each end only goes in and out there. Further in, skin that faces that
/// way can be pulled to the side as well, such as a wedge or a lip.
const TIP: f32 = 0.12;

/// How much further than the hand skin goes at most when it goes mostly toward the camera or
/// away from it.
const MOST_GAIN: f32 = 1.5;

/// Skin that faces this much along a head is the end of it, where that rounds off. The
/// brow over a snout can face as much to the front.
const IS_END: f32 = 0.6;
/// How far a neck that covers the skin of a head can be from that, relative to its length.
const COVERED: f32 = 0.25;
/// How far a bone inside a head reaches at most, relative to how deep it is under the skin, and
/// how thin it can get, in meters.
const BURIED: f32 = 0.8;
const THINNEST: f32 = 0.001;
/// The skin of a neck in a head stays this deep when that is pushed in, relative to the length
/// of the head, unless it was less deep before.
const DEEP_ENOUGH: f32 = 0.05;
/// So many rows of numbers at the end of a neck go under the skin of the head that grows from
/// it, unless they stick out by more than this, relative to the length of the head.
const RIM: usize = 4;
/// Skin that is less deep than this holds on less firmly, relative to the length of the head.
const FIRM: f32 = 0.03;
/// A pull takes a neck in by this share at most, and the end of it by that.
const MOST_LESS: [f32; 2] = [0.4, 0.9];
const STICKS_OUT: f32 = 0.08;
/// The skin of a limb is what shows if it is no further from there than this, in meters.
const SHOWS: f32 = 0.003;
/// How softly the skin of a head can run into the neck.
const SOFTNESSES: [f32; 2] = [0.005, 0.3];
/// The most that the skin of a head jumps out to a neck that covers it.
const MOST_COVERED: f32 = 4.0;

/// Which way the skin goes.
#[derive(Clone, Copy)]
struct Way {
    /// Out of the body, as it looks from the camera.
    seen: Vec3,
    /// Whether it changes how wide the body is, and not how deep.
    is_width: bool,
    /// How far the skin was from the bone.
    from: f32,
}

/// Where a ray meets the plane through `hit` that faces the camera, from there.
pub(crate) fn pulled([hit, facing]: [Vec3; 2], origin: Vec3, ray: Vec3) -> Option<Vec3> {
    let ahead = (hit - origin).dot(facing) / ray.dot(facing);
    (ahead.is_finite() && ahead > 0.0).then(|| origin + ray * ahead - hit)
}

impl Molding {
    /// Works out whether a pull makes the body wider or deeper. That is up to how the
    /// skin faces there and where the pointer goes. `None` if it only goes along the body.
    fn way(&self, pull: Vec3) -> Option<Way> {
        let out = (self.hit - self.along).normalize_or_zero();
        let goes = pull.normalize_or_zero();
        if self.is_round {
            let seen = out.reject_from_normalized(self.facing);
            // In the middle of the body, any way is out of it.
            let seen = match seen.length() < ANY_SIDE {
                true => goes,
                false => seen.normalize(),
            };
            return (goes.dot(seen).abs() > LEAST_OUT).then(|| Way {
                seen,
                is_width: true,
                from: self.hit.distance(self.along),
            });
        }
        let [side, _, front] = self.bone.frame_at(self.bone.coords(self.hit).t);
        let ways = [(side, true), (front, false)].map(|(axis, is_width)| {
            let seen = axis.reject_from_normalized(self.facing);
            let faces = out.dot(axis);
            let follows = goes.dot(seen.normalize_or_zero());
            let score = if seen.length() < LEAST_SEEN {
                0.0
            } else {
                (faces.abs() + ANY_SIDE) * follows.abs() * seen.length()
            };
            // In the middle of the body, any way is out of it.
            let sign = if faces.abs() < ANY_SIDE {
                follows
            } else {
                faces
            };
            (score, axis * sign.signum(), is_width)
        });
        let [wide, deep] = ways;
        let (score, axis, is_width) = if wide.0 >= deep.0 { wide } else { deep };
        (score > LEAST_OUT).then(|| Way {
            seen: axis.reject_from_normalized(self.facing),
            is_width,
            from: reach(&self.bone, self.along, axis),
        })
    }
}

/// How much of a pull has to go in or out, to count as one.
const LEAST_OUT: f32 = 0.03;

/// How far the flesh of a bone reaches from a place on it.
pub(crate) fn reach(bone: &TaperedCapsule, from: Vec3, way: Vec3) -> f32 {
    let (mut low, mut high) = (0.0, bone.bounding_sphere().1);
    for _ in 0..24 {
        let middle = 0.5 * (low + high);
        if bone.distance(from + way * middle).value < 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}

/// Makes the bone inside a head shorter, to a part of its length in `body`. Eyes on it stay
/// where they are.
fn shorten(document: &mut Document, body: &Armature, head: &str, part: f32) {
    let Some(head) = body.heads().iter().find(|own| *own.name == *head) else {
        return;
    };
    let Some(joint) = body.find(&head.home) else {
        return;
    };
    let ends = [
        body.start_of_bone(joint),
        body.joint_at_rest(joint).position,
    ];
    let end = ends[0].lerp(ends[1], part);
    document.also(|document| document.drag(&head.home, end, true));
    for eye in body.eyes().iter().filter(|eye| eye.home == head.home) {
        let eye = Eye {
            along: (eye.along / part).min(1.0),
            ..eye.clone()
        };
        document.also(|document| document.set_eye(&eye));
    }
}

impl Studio {
    /// Takes hold of the skin under a ray. Returns false if there is none.
    ///
    /// Where limbs run into each other, a pull that only changes the skin near it goes to
    /// the one with the joint `chosen`, if that is one of them.
    pub fn press_shape(&mut self, camera: &OrbitCamera, ray: Vec3, chosen: Option<usize>) -> bool {
        let hit = self.seen().raycast(camera.eye(), ray);
        self.side_pull = None;
        // The neck in a head shows where the head is narrower.
        if self.shapes_spot && hit.is_some_and(|hit| self.shows(chosen, hit)) {
            self.pinch = None;
            self.side_pull = self.take_side(camera, ray, chosen);
            if self.side_pull.is_some() {
                return true;
            }
        }
        let head = hit.and_then(|hit| self.flesh().head_at(hit));
        self.pinch = head.and_then(|head| self.pinch(camera, hit?, head));
        if self.pinch.is_none() && self.shapes_spot {
            self.side_pull = self.take_side(camera, ray, chosen);
            if self.side_pull.is_some() {
                return true;
            }
            // Where a head grows out of a thick neck, the back of it is inside of that.
            let mut heads = self.flesh().heads().iter();
            let covered = heads.find(|head| {
                let away = hit.map_or(f32::INFINITY, |hit| head.distance(hit).value);
                away < COVERED * head.posed.length
            });
            if let Some(head) = covered {
                self.pinch = self.pinch(camera, hit.unwrap_or_default(), head);
                return self.pinch.is_some();
            }
            if hit.and_then(|hit| self.cover(hit, None)).is_none() {
                self.drop_joint();
                return false;
            }
            let hit = self.seen().raycast(camera.eye(), ray);
            let head = hit.and_then(|hit| self.flesh().head_at(hit));
            self.pinch = head.and_then(|head| self.pinch(camera, hit?, head));
        }
        if self.pinch.is_none() {
            self.molding = self.mold(camera, ray);
        }
        self.pinch.is_some() || self.molding.is_some()
    }

    /// Whether a pull only changes the skin near it, and not how thick the body is there.
    pub fn shapes_spot(&self) -> bool {
        self.shapes_spot
    }

    pub fn shape_spot(&mut self, only: bool) {
        self.shapes_spot = only;
    }

    /// The head that was pulled last, or else the first.
    fn pinched_head(&self) -> Option<&Head> {
        let mut heads = self.armature.heads().iter();
        let last = heads.find(|head| Some(&head.name) == self.pinched.as_ref());
        last.or(self.armature.heads().first())
    }

    /// How far around such a pull reaches, and how softly the head runs into the neck.
    pub fn shape_dials(&self) -> Vec<Dial> {
        let has_heads = !self.armature.heads().is_empty();
        let reach = Dial {
            label: "Reach".to_owned(),
            value: self.pinch_size,
            range: PINCHES,
        };
        let is_used = self.shapes_spot || has_heads;
        let neck = self.pinched_head().map(|head| Dial {
            label: "Into the neck".to_owned(),
            value: head.softness,
            range: SOFTNESSES,
        });
        is_used.then_some(reach).into_iter().chain(neck).collect()
    }

    pub fn set_shape_dial(&mut self, index: usize, value: f32) {
        if index == 0 {
            self.pinch_size = value.clamp(PINCHES[0], PINCHES[1]);
            return;
        }
        let Some(head) = self.pinched_head() else {
            return;
        };
        let head = Head {
            softness: value.clamp(SOFTNESSES[0], SOFTNESSES[1]),
            ..head.clone()
        };
        self.hold_all();
        let twin = twin_name(&head.name).filter(|_| self.is_mirrored());
        let names = [Some(&*head.name), twin.as_deref()];
        if let Some(document) = &mut self.document {
            document.start_over();
            for name in names.into_iter().flatten() {
                document.also(|document| document.set_head_shape(name, &head));
            }
            let Some(armature) = document.build().armature else {
                return;
            };
            self.armature = armature;
        } else if let Some(own) = self.armature.head_mut(&head.name) {
            *own = head;
        }
        self.reshaped();
    }

    /// Whether the skin that shows here is that of the limb with this joint.
    fn shows(&self, chosen: Option<usize>, hit: Vec3) -> bool {
        let limb = chosen.and_then(|joint| self.handle_name(joint).rsplit_once('.'));
        let Some((limb, _)) = limb else {
            return false;
        };
        let mut parts = self.flesh().parts().iter();
        parts.any(|part| {
            let own = part.name.rsplit_once('.');
            own.is_some_and(|(name, _)| name == limb)
                && part.posed.shape().is_some()
                && part.posed.distance(hit).value.abs() < SHOWS
        })
    }

    /// Whether a limb starts at the last joint of another.
    fn grows_from_end(&self, limb: &str, from: &str) -> bool {
        let limb_of = |joint| self.armature.name(joint).rsplit_once('.');
        let mut joint = self.armature.find(&format!("{limb}.1"));
        while let Some((own, index)) = joint.and_then(limb_of) {
            if own == from {
                let next = index.parse::<usize>().map(|i| format!("{from}.{}", i + 1));
                return next.is_ok_and(|next| self.armature.find(&next).is_none());
            }
            if own != limb {
                return false;
            }
            joint = joint.and_then(|joint| self.armature.parent_of(joint));
        }
        false
    }

    /// What other limbs with a skin of their own have inside of a head.
    fn under(&self, head: &PosedHead) -> Vec<Under> {
        let own = head.home.rsplit_once('.').map(|(limb, _)| limb);
        let mut limbs: Vec<&str> = Vec::new();
        for part in self.flesh().parts() {
            if let Some((limb, _)) = part.name.rsplit_once('.')
                && part.posed.shape().is_some()
                && Some(limb) != own
                && !limbs.contains(&limb)
            {
                limbs.push(limb);
            }
        }
        let limbs = limbs.into_iter().filter_map(|name| {
            let (limb, contour, places) = self.skin_places(name)?;
            // The end of the neck that a head grows from is inside of it, and never shows.
            let rows = contour.means().len();
            let is_neck = own.is_some_and(|own| self.grows_from_end(own, name));
            let rim = |index: usize| {
                let behind = (rows - 1 - index / contour.spokes()) as f32;
                (1.0 - behind / RIM as f32).max(0.0) * f32::from(u8::from(is_neck))
            };
            let inside = DEEP_ENOUGH * head.posed.length;
            let spots = places
                .into_iter()
                .enumerate()
                .filter_map(|(index, [on, at])| {
                    let mut depth = -head.distance(at).value;
                    let firm = depth / (FIRM * head.posed.length);
                    let mut hold = eased(firm.clamp(0.0, 1.0));
                    let mut most = MOST_LESS[0];
                    if depth > -STICKS_OUT * head.posed.length {
                        depth += rim(index) * (inside - depth).max(0.0);
                        hold = hold.max(rim(index));
                        most += (MOST_LESS[1] - most) * rim(index);
                    }
                    let away = at.distance(on);
                    (depth > 0.0 && away > 1e-5).then(|| Buried {
                        index,
                        on,
                        out: (at - on) / away,
                        away,
                        depth,
                        hold,
                        most,
                    })
                });
            let spots: Vec<_> = spots.collect();
            (!spots.is_empty()).then_some(Under {
                limb,
                contour,
                spots,
            })
        });
        limbs.collect()
    }

    /// Takes hold of the skin of a head at `hit`.
    fn pinch(&self, camera: &OrbitCamera, hit: Vec3, head: &PosedHead) -> Option<Pinch> {
        const H: f32 = 1e-3;
        let mut heads = self.armature.heads().iter();
        let own = heads.find(|own| own.name == head.name)?;
        let spot = head.spot(hit);
        let length = head.posed.length;
        let front = head.posed.turn * Vec3::Z;
        let away = |by: f32| head.distance(hit + front * by * length).value;
        let faces = (away(H) - away(-H)) / (2.0 * H * length);
        let [back, tip] = own.map.ends();
        let rounds_off = match faces > 0.0 {
            true => spot.along > 1.0 - tip,
            false => spot.along < back,
        };
        let end = (faces.abs() > IS_END && rounds_off).then_some(usize::from(faces > 0.0));
        let out = match end {
            Some(0) => -front,
            Some(_) => front,
            None => spot.out,
        };
        let [_, up, facing] = camera.axes();
        let seen = out.reject_from_normalized(facing);
        // From straight ahead, the tip can only go to the side.
        let end = end.filter(|_| seen.length() >= LEAST_SEEN);
        let from_end = spot.along.min(1.0 - spot.along);
        let slants = end.filter(|_| from_end > TIP);
        let end = end.filter(|_| slants.is_none());
        let seen = match end {
            Some(_) => seen,
            None => spot.out.reject_from_normalized(facing),
        };
        // The side of a snout, seen from the side, can go along it too.
        let near_end = match spot.along {
            _ if slants == Some(0) => Some((0, -front)),
            along if slants.is_some() || along > 1.0 - NEAR_END => Some((1, front)),
            along if along < NEAR_END => Some((0, -front)),
            _ => None,
        };
        let near_end = near_end.map(|(end, out)| (end, out.reject_from_normalized(facing)));
        let near_end = near_end.filter(|(_, seen)| end.is_none() && seen.length() >= LEAST_SEEN);
        let skin = own.map.skin(spot.along, spot.around) * length;
        let (sin, cos) = (spot.around * PI).sin_cos();
        let side = if head.inside(hit).x < 0.0 { -1.0 } else { 1.0 };
        let ways = [front, head.posed.turn * Vec3::new(side * cos, -sin, 0.0)];
        Some(Pinch {
            hit,
            facing,
            faces: end.is_none() && seen.length() < FACING,
            // Skin that faces the camera comes closer with a pull up.
            seen: if seen.length() < FACING { up } else { seen },
            head: own.clone(),
            covered: (spot.away / skin.max(1e-4)).clamp(1.0, MOST_COVERED),
            end,
            near_end,
            straight: if slants.is_some() { SLANTS } else { STRAIGHT },
            length,
            size: self.pinch_size,
            spot,
            under: self.under(head),
            bared: self.bared(head, None).unwrap_or_default(),
            ways,
        })
    }

    /// Pulls the head in hand into another shape, and its twin if the mirror is on.
    fn pull_head(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some(pinch) = &mut self.pinch else {
            return true;
        };
        let Some(pull) = pulled([pinch.hit, pinch.facing], origin, ray) else {
            return true;
        };
        if let Some((end, seen)) = pinch.near_end {
            if pull.length() < START * pinch.spot.away {
                return true;
            }
            pinch.near_end = None;
            if pull.normalize().dot(seen.normalize()).abs() > pinch.straight {
                (pinch.end, pinch.seen) = (Some(end), seen);
            }
        }
        let looks = pinch.seen.length();
        let by = pull.dot(pinch.seen) / (looks * looks.max(1.0 / MOST_GAIN));
        let away = pinch.spot.away.max(1e-4);
        let HeadSpot { along, around, .. } = pinch.spot;
        // The nose, or the crown of a skull, can go in further than the bone inside if that gets
        // shorter too.
        let shorter = match pinch.end {
            Some(1) if self.document.is_some() => pinch.head.shortened(-by / pinch.length),
            _ => None,
        };
        let bone = shorter.as_ref().map_or(1.0, |(_, bone)| *bone);
        let mut flow = None;
        let head = match pinch.end {
            Some(_) if shorter.is_some() => shorter.map(|(head, _)| head),
            Some(end) => pinch.head.stretched(end, by / pinch.length),
            None => {
                // The skin goes where the hand goes. Only skin that faces the camera comes
                // closer with a pull up, because nothing else could bring it out.
                let (by, slide) = match pinch.faces {
                    true => (by, pinch.slide(pull - by * pinch.seen)),
                    false => (pull.dot(pinch.spot.out), pinch.slide(pull)),
                };
                let by = (1.0 + by / away) * pinch.covered;
                let place = [along, around];
                let (head, slid) = pinch.head.flowed(place, by, slide, pinch.size);
                flow = Some(slid);
                Some(head)
            }
        };
        let Some(head) = head else {
            return true;
        };
        let is_more = pinch.end.is_some() || head.mouth != pinch.head.mouth;
        let was = pinch.head.clone();
        let name = pinch.head.name.clone();
        let twin = twin_name(&name).filter(|_| self.is_mirrored());
        self.pinched = Some(name.clone());
        self.hold_all();
        let Some(grab) = &self.grab else {
            return true;
        };
        // What expressions hold goes along with the skin.
        let body = &grab.before.armature;
        let carried = |name: &str| -> Vec<Tug> {
            let home = body.heads().iter().find(|own| *own.name == *name);
            let tugs = body.tugs().iter();
            let own = tugs.filter(|tug| home.is_some_and(|own| own.home == tug.home));
            own.map(|tug| was.carried(&head, bone, flow.as_ref(), tug))
                .collect()
        };
        let mut tugs = carried(&name);
        tugs.extend(twin.iter().flat_map(|twin| carried(twin)));
        let body = body.clone();
        let Some(document) = &mut self.document else {
            if let Some(own) = self.armature.head_mut(&name) {
                *own = head;
            }
            self.keep_hold(&body, tugs);
            self.reshaped();
            return true;
        };
        let set = |document: &mut Document, name: &str| match is_more {
            true => document.set_head_shape(name, &head),
            false => document.set_skin(name, &head.map),
        };
        if !set(document, &name) {
            return false;
        }
        let other = twin.clone();
        if let Some(twin) = twin {
            document.also(|document| set(document, &twin));
        }
        if bone != 1.0 {
            let heads = [Some(&*name), other.as_deref()];
            for name in heads.into_iter().flatten() {
                shorten(document, &body, name, bone);
            }
        }
        let Some(mut armature) = document.build().armature else {
            return false;
        };
        // So do ears and horns.
        let heads = [Some(&*name), other.as_deref()];
        let seats: Vec<_> = heads
            .into_iter()
            .flatten()
            .flat_map(|name| armature.reseated_on(name, &body, flow.as_ref()))
            .collect();
        for (joint, to) in &seats {
            let limb = armature.name(*joint);
            document.also(|document| document.drag(limb, *to, true));
        }
        // And eyes, which come out to the skin by themselves but do not slide with it.
        let heads = [Some(&*name), other.as_deref()].into_iter().flatten();
        let eyes = heads.flat_map(|name| armature.eyes_on(name, &body, flow.as_ref()));
        let eyes: Vec<_> = eyes.collect();
        for eye in &eyes {
            document.also(|document| document.set_eye(eye));
        }
        let is_seated = seats.is_empty() && eyes.is_empty();
        if let Some(built) = document.build().armature.filter(|_| !is_seated) {
            armature = built;
        }
        self.armature = armature;
        self.keep_hold(&body, tugs);
        self.reshaped();
        self.cover_bone(&name);
        self.cover_neck(&name);
        true
    }

    /// How far the end of the bone inside a head sticks out on each side, or would with another
    /// radius. It needs some skin over it, or that swells where they run into each other.
    fn bared(&self, head: &PosedHead, radius: Option<f32>) -> Option<Vec<f32>> {
        let tip = self.flesh().part(&head.home)?.posed.end();
        let joint = self.armature.find(&head.home)?;
        let radius = radius.unwrap_or_else(|| self.armature.joint_at_rest(joint).radius);
        // Its end is round, so it can come out ahead too, such as at the brow of a head that
        // hangs forward.
        let level = [0.0, 0.5, 0.87, 1.0_f32];
        let around = level.into_iter().flat_map(|ahead| {
            let way = Vec3::new((1.0 - ahead * ahead).sqrt(), 0.0, ahead);
            (0..16).map(move |i| Quat::from_rotation_z(i as f32 * TAU / 16.0) * way)
        });
        let out = around.map(|way| {
            head.distance(tip + head.posed.turn * way * radius / BURIED)
                .value
        });
        Some(out.collect())
    }

    /// Makes the end of the bone inside a head thinner, and that of its twin, where it would
    /// stick out of skin that is pushed in.
    fn cover_bone(&mut self, name: &str) {
        let heads = self.flesh().heads();
        let twin = twin_name(name).filter(|_| self.is_mirrored());
        let names = [Some(name), twin.as_deref()];
        let sticks_out = |name: &str| -> Option<(String, f32)> {
            let head = heads.iter().find(|head| *head.name == *name)?;
            let joint = self.armature.find(&head.home)?;
            let radius = self.armature.joint_at_rest(joint).radius;
            // What stuck out before may go on doing that, but no further.
            let before = self.pinch.as_ref().map_or(&[][..], |pinch| &pinch.bared);
            let before = before.iter().copied().chain(std::iter::repeat(0.0));
            let out = |radius: f32| self.bared(head, Some(radius)).unwrap_or_default();
            let further = out(radius).into_iter().zip(before);
            let further: Vec<bool> = further
                .map(|(now, was)| now > was.max(0.0) + 1e-5)
                .collect();
            if !further.contains(&true) {
                return None;
            }
            let is_out = |radius: f32| {
                let mut sides = out(radius).into_iter().zip(&further);
                sides.any(|(now, further)| *further && now > 0.0)
            };
            let steps = std::iter::successors(Some(radius), |radius| Some(0.9 * radius));
            let mut fits = steps.skip_while(|radius| *radius > THINNEST && is_out(*radius));
            Some((head.home.to_string(), fits.next()?.max(THINNEST)))
        };
        let thinner: Vec<_> = names.into_iter().flatten().filter_map(sticks_out).collect();
        let Some(document) = self.document.as_mut().filter(|_| !thinner.is_empty()) else {
            return;
        };
        for (joint, radius) in &thinner {
            document.also(|document| document.set_radius(joint, *radius));
        }
        if let Some(armature) = document.build().armature {
            self.armature = armature;
            self.reshaped();
        }
    }

    /// Takes the skin of a neck along where that of the head around it is pushed in. Its rim
    /// would come out of the cheeks.
    fn cover_neck(&mut self, name: &str) {
        let mut heads = self.flesh().heads().iter();
        let Some((pinch, head)) = self.pinch.as_ref().zip(heads.find(|it| *it.name == *name))
        else {
            return;
        };
        let under = pinch.under.iter();
        let thinner = under.filter_map(|under| Some((under.limb.clone(), under.covered(head)?)));
        let thinner: Vec<_> = thinner.collect();
        let Some(document) = self.document.as_mut().filter(|_| !thinner.is_empty()) else {
            return;
        };
        for (limb, skin) in &thinner {
            document.also(|document| document.set_limb_skin(limb, skin));
        }
        if let Some(armature) = document.build().armature {
            self.armature = armature;
            self.reshaped();
        }
    }

    /// Lets the pulls of expressions hold the skin that they held in `before`, as a part of
    /// the drag that gave the body another shape. `carried` are those that are known to have
    /// gone somewhere.
    fn keep_hold(&mut self, before: &Armature, carried: Vec<Tug>) {
        if before.tugs().is_empty() {
            return;
        }
        let bodies = [before, &self.armature].map(Armature::compile);
        let [Ok(was), Ok(now)] = bodies else {
            return;
        };
        let moved = before.tugs().iter().filter_map(|old| {
            let mut known = carried.iter();
            let tug = known.find(|tug| tug.name == old.name).unwrap_or(old);
            let tug = tug.settled(&now, old, &was)?;
            (tug != *old).then_some(tug)
        });
        let moved: Vec<_> = moved.collect();
        if moved.is_empty() {
            return;
        }
        if let Some(document) = &mut self.document {
            document.also(|document| document.carry_tugs(&moved));
            // As the file rounds them.
            if let Some(armature) = document.build().armature {
                self.armature = armature;
            }
        } else {
            for tug in moved {
                self.armature.set_tug(tug);
            }
        }
    }

    fn mold(&self, camera: &OrbitCamera, ray: Vec3) -> Option<Molding> {
        let hit = self.seen().raycast(camera.eye(), ray)?;
        let weights = self.flesh().weights(hit, 0.0);
        let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let bone = &part.posed;
        let mut along = bone.start().lerp(bone.end(), bone.coords(hit).t);
        let [_, _, facing] = camera.axes();
        let spot = self.around(&part.name, hit)?;
        let mut spot = spot;
        let mut muscle = None;
        if let [(before, _), (after, _)] = spot[..] {
            let up = |joint: &JointId| self.armature.parent_of(*joint);
            let between = std::iter::successors(Some(after), up);
            let mut between = between.take_while(|joint| *joint != before);
            let belly = between.find(|joint| self.armature.is_belly(*joint));
            let handle = |joint| self.handles().iter().find(|handle| handle.joint == joint);
            if let (Some(from), Some(to), Some(belly)) = (handle(before), handle(after), belly) {
                let line = to.position - from.position;
                let t = (hit - from.position).dot(line) / line.length_squared().max(1e-12);
                let t = t.clamp(0.0, 1.0);
                let [a, b, c] = [before, belly, after].map(|j| self.armature.joint_at_rest(j));
                let [a, b, c] = [a, b, c].map(|joint| joint.position);
                let at = (a.distance(b) / a.distance(c).max(1e-6)).clamp(0.05, 0.95);
                // How much each has to do with the place.
                let (first, middle, last) = match t < at {
                    true => (1.0 - t / at, t / at, 0.0),
                    false => (0.0, (1.0 - t) / (1.0 - at), (t - at) / (1.0 - at)),
                };
                // The nearer one does most of it, so that a biceps swells and leaves the
                // shoulder alone. The place itself changes by all of it.
                let all: f32 = [first, middle, last].map(|near| near.powi(4)).iter().sum();
                let [first, middle, last] = [first, middle, last].map(|near| near.powi(3));
                spot = vec![(before, first / all), (after, last / all)];
                let share = middle / all;
                muscle = Some(Swelling {
                    belly,
                    end: after,
                    at,
                    share,
                });
                along = from.position + line * t;
            }
        }
        Some(Molding {
            hit,
            facing,
            bone: bone.clone(),
            along,
            is_round: muscle.is_some() || bone.inv_length() == 0.0,
            muscle,
            spot,
            way: None,
        })
    }

    /// Makes the body as wide or deep as the pointer pulls the skin in hand. Returns false
    /// if the creature's file keeps that from changing.
    pub fn pull_shape(&mut self, origin: Vec3, ray: Vec3) -> bool {
        if self.pinch.is_some() {
            return self.pull_head(origin, ray);
        }
        if self.side_pull.is_some() {
            return self.pull_side(origin, ray);
        }
        let Some(molding) = &mut self.molding else {
            return true;
        };
        let Some(pull) = pulled([molding.hit, molding.facing], origin, ray) else {
            return true;
        };
        if molding.way.is_none() {
            let [a, b] = molding.bone.radii();
            if pull.length() < START * a.max(b) {
                return true;
            }
            molding.way = molding.way(pull);
        }
        let Some(way) = molding.way else {
            return true;
        };
        // So that the skin stays under the pointer.
        let by = pull.dot(way.seen) / way.seen.length_squared();
        let more = by / way.from.max(1e-4);
        let spot = molding.spot.clone();
        let (is_round, muscle) = (molding.is_round, molding.muscle);
        // Every pull starts over from the body as it was.
        self.hold_all();
        let Some(grab) = &self.grab else {
            return true;
        };
        let before = grab.before.armature.clone();
        let shapes = spot.iter().map(|(joint, share)| {
            let shape = Shape {
                radius: before.joint_at_rest(*joint).radius,
                aspect: before.aspect(*joint),
            };
            let by = 1.0 + more * share;
            let shape = if is_round {
                let [thin, thick] = THICKNESS;
                let radius = (shape.radius * by).clamp(thin, thick);
                Shape { radius, ..shape }
            } else {
                molded(shape, way.is_width, by)
            };
            (*joint, shape)
        });
        let shapes: Vec<_> = shapes.collect();
        let muscle = muscle.map(|muscle| {
            let was = before.joint_at_rest(muscle.belly).radius;
            let radius = was * (1.0 + more * muscle.share);
            let limb = |radii: [f32; 2]| radii[0] + (radii[1] - radii[0]) * muscle.at;
            let [a, b] = [shapes[0], shapes[1]].map(|(joint, shape)| (joint, shape.radius));
            let now = limb([a.1, b.1]);
            // Small enough to be gone is up to the Muscle tool.
            let least = (was / limb([a.0, b.0].map(|j| before.joint_at_rest(j).radius))).min(GONE);
            let size = (radius / now).clamp(least, LARGEST);
            Muscle {
                belly: muscle.belly,
                end: muscle.end,
                radius: size * now,
                size,
            }
        });
        self.set_shapes(&before, &shapes, muscle)
    }

    /// Gives points of one limb another shape than they had in `before`, and their twins
    /// if the mirror is on. The limbs on the sides of the body there come along.
    pub(crate) fn set_shapes(
        &mut self,
        before: &Armature,
        shapes: &[(JointId, Shape)],
        muscle: Option<Muscle>,
    ) -> bool {
        let name = |joint: JointId| before.name(joint).to_owned();
        if self.document.is_none() {
            let mut armature = before.clone();
            for (joint, shape) in shapes {
                armature.set_radius(*joint, shape.radius);
                armature.set_aspect(*joint, shape.aspect);
            }
            if let Some(muscle) = muscle {
                armature.set_radius(muscle.belly, muscle.radius);
            }
            for (joint, to) in armature.reseated(before) {
                armature.move_joint(&Pose::default(), joint, to, Follow::Limb);
            }
            self.armature = armature;
            self.keep_hold(before, Vec::new());
            self.reshaped();
            return true;
        }
        let named: Vec<_> = shapes
            .iter()
            .map(|(at, shape)| (name(*at), *shape))
            .collect();
        let twins = named
            .iter()
            .map(|(at, shape)| Some((self.other(at)?.to_string(), *shape)));
        let twins: Option<Vec<_>> = twins.collect();
        let swells = muscle.map(|muscle| (name(muscle.end), muscle.size));
        let other = swells.as_ref().and_then(|(end, _)| self.other(end));
        let Some(document) = &mut self.document else {
            return false;
        };
        if !document.set_shape(&named) {
            return false;
        }
        if let Some((end, size)) = &swells {
            for end in [Some(end.as_str()), other.as_deref()].into_iter().flatten() {
                document.also(|document| document.set_muscle(end, *size));
            }
        }
        if let Some(twins) = twins {
            document.also(|document| document.set_shape(&twins));
        }
        let Some(mut armature) = document.build().armature else {
            return false;
        };
        let seats = armature.reseated(before);
        for (joint, to) in &seats {
            let limb = armature.name(*joint);
            document.also(|document| document.drag(limb, *to, true));
        }
        if !seats.is_empty()
            && let Some(built) = document.build().armature
        {
            armature = built;
        }
        self.armature = armature;
        self.keep_hold(before, Vec::new());
        self.reshaped();
        true
    }

    /// Lets go of the skin.
    pub fn release_shape(&mut self) {
        self.molding = None;
        self.pinch = None;
        self.side_pull = None;
        self.drop_joint();
    }
}

/// A shape made this much wider or deeper, while the other stays as it is.
fn molded(shape: Shape, is_width: bool, by: f32) -> Shape {
    let flat = shape.aspect.sqrt();
    let [mut width, mut depth] = [shape.radius * flat, shape.radius / flat];
    let [thin, thick] = THICKNESS;
    let (changed, other) = if is_width {
        (&mut width, depth)
    } else {
        (&mut depth, width)
    };
    let least = thin.max(other / FLATTEST);
    let most = thick.min(other * FLATTEST);
    *changed = (*changed * by).max(least).min(most);
    if (*changed / other).ln().abs() < ROUND {
        *changed = other;
    }
    Shape {
        radius: (width * depth).sqrt(),
        aspect: width / depth,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use flesh_creature::{Clay, Document};

    use super::*;

    #[test]
    fn a_pull_leaves_the_other_way_alone() {
        let sides = |shape: Shape| {
            let flat = shape.aspect.sqrt();
            [shape.radius * flat, shape.radius / flat]
        };
        let round = Shape {
            radius: 0.1,
            aspect: 1.0,
        };
        let wide = molded(round, true, 1.8);
        let [width, depth] = sides(wide);
        assert!((width - 0.18).abs() < 1e-6 && (depth - 0.1).abs() < 1e-6);
        let [width, depth] = sides(molded(wide, false, 0.5));
        assert!((width - 0.18).abs() < 1e-6 && (depth - 0.05).abs() < 1e-6);
        // It never folds inside out, and round is easy to find again.
        for by in [-3.0, 0.0, 1000.0] {
            let [width, depth] = sides(molded(round, true, by));
            let ratio = width / depth;
            assert!((0.19..=5.01).contains(&ratio), "{ratio}");
        }
        assert_eq!(molded(wide, true, 1.0 / 1.77).aspect, 1.0);
    }

    /// A new torso with the mirror on.
    fn torso(name: &str) -> (Studio, PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let document = Document::create_from(&path, Clay::Torso).unwrap();
        let mut studio = Studio::open(document).unwrap();
        studio.set_mirror(true);
        (studio, path)
    }

    /// Looks straight at the front, or from the side.
    fn look(studio: &Studio, yaw: f32) -> OrbitCamera {
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.zoom(-0.8);
        (camera.yaw, camera.pitch) = (yaw, 0.0);
        camera
    }

    /// Drags the skin that is seen at one point toward another.
    fn drag(studio: &mut Studio, camera: &OrbitCamera, from: Vec3, to: Vec3) {
        let [a, b] = [from, to].map(|at| camera.locate(at));
        assert!(studio.press_shape(camera, camera.ray(a[0], a[1]), None));
        for i in 0..=8 {
            let t = i as f32 / 8.0;
            let [x, y] = [0, 1].map(|i| a[i] + (b[i] - a[i]) * t);
            assert!(studio.pull_shape(camera.eye(), camera.ray(x, y)));
        }
        studio.release_shape();
    }

    #[test]
    fn a_head_is_pulled_into_another_shape() {
        let (_, path) = torso("faces");
        let beast = "
            creature Beast { anatomy {
              spline neck {
                points = [(0, 0, 0), (0, 0.3, 0.1)]
                radius = [0.08, 0.05]
              }
              bone snout {
                parent = neck.points[1]
                points = [(0, 0, 0), (0, -0.02, 0.3)]
                radius = 0.02
              }
              head face { parent = snout.points[1] }
              expression noseSneer {}
              tug held_l {
                of = noseSneer
                parent = snout.points[1]
                at = (0.2, 0, 0.45)
                reach = 0.2
                pull = (0, 0.05, 0)
              }
              tug held_r {
                of = noseSneer
                parent = snout.points[1]
                at = (-0.2, 0, 0.45)
                reach = 0.2
                pull = (0, 0.05, 0)
              }
            } }";
        std::fs::write(&path, beast).unwrap();
        let text_of = |studio: &Studio| studio.document.as_ref().unwrap().text();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        assert_eq!(studio.flesh().heads().len(), 1);
        // How high above the skin an expression holds it.
        let high = |studio: &Studio| {
            let tugs = studio.armature.tugs().iter();
            let high = tugs.map(|tug| studio.flesh.distance(tug.center(&studio.flesh).unwrap()));
            high.map(|high| high.value).collect::<Vec<_>>()
        };
        let held = high(&studio);
        let before = text_of(&studio);

        // The cheek from the front, and then the top of the snout from the side.
        let place = studio.flesh().heads()[0].posed;
        let at = |q: Vec3| place.origin + place.turn * (q * place.length);
        let cheek = |studio: &Studio, x: f32| skin(studio, at(Vec3::Z * 0.45), Vec3::X * x);
        let was = cheek(&studio, 1.0);
        let camera = look(&studio, 0.0);
        let from = at(Vec3::Z * 0.45) + Vec3::X * (was - 0.004);
        drag(&mut studio, &camera, from, from + Vec3::X * 0.02);
        let [left, right] = [1.0, -1.0].map(|x| cheek(&studio, x));
        assert!(left > was + 0.008, "{was} {left}");
        assert!((left - right).abs() < 1e-3);
        // The expression still holds it.
        assert_eq!(held.len(), 2);
        for (was, is) in held.iter().zip(high(&studio)) {
            assert!((was - is).abs() < 1e-3, "{was} {is}");
        }
        let wide = text_of(&studio);

        let bridge = |studio: &Studio| skin(studio, at(Vec3::Z * 0.75), Vec3::Y);
        let was = bridge(&studio);
        let camera = look(&studio, std::f32::consts::FRAC_PI_2);
        let from = at(Vec3::Z * 0.75) + Vec3::Y * (was - 0.003);
        drag(&mut studio, &camera, from, from - Vec3::Y * 0.01);
        assert!(bridge(&studio) < was - 0.004);

        // It is one step back each, and the file says it all.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.heads(), studio.armature.heads());
        studio.undo();
        assert_eq!(text_of(&studio), wide);
        studio.undo();
        assert_eq!(text_of(&studio), before);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_end_of_a_neck_stays_in_the_head_that_grows_from_it() {
        let (_, path) = torso("nape");
        let beast = "
            creature Beast { anatomy {
              bone neck {
                points = [(0, 0, 0), (0, 0.15, 0), (0, 0.3, 0)]
                radius = [0.07, 0.06, 0.05]
                skin = [
                  [1, 1, 1, 1, 1, 1, 1, 1],
                  [1, 1, 1, 1, 1, 1, 1, 1],
                  [1, 1, 1, 1, 1, 1, 1, 1],
                  [1, 1, 1, 1, 1, 1, 1, 1],
                  [1, 1, 1, 1, 1, 1, 1, 1],
                  [1, 1, 1, 1, 1, 1, 1, 1],
                  [1, 1, 1, 1, 1, 1, 1, 1]
                ]
              }
              bone snout {
                parent = neck.points[2]
                points = [(0, 0, -0.06), (0, 0, 0.24)]
                radius = 0.01
              }
              head face { parent = snout.points[1] }
            } }";
        std::fs::write(&path, beast).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let rim = |studio: &Studio| {
            let (_, contour, places) = studio.skin_places("neck").unwrap();
            let head = &studio.flesh().heads()[0];
            let rim = places[places.len() - contour.spokes()..].iter();
            rim.map(|[_, at]| head.distance(*at).value)
                .fold(f32::MIN, f32::max)
        };
        let lower = |studio: &Studio| {
            let (_, contour, _) = studio.skin_places("neck").unwrap();
            contour.numbers()[..3 * contour.spokes()].to_vec()
        };
        let (before, below) = (text(&studio), lower(&studio));
        let front = look(&studio, 0.0);
        studio.shape_spot(true);
        let cheek = Vec3::new(0.0, 0.3, 0.02);
        for _ in 0..3 {
            let at = cheek + Vec3::X * (skin(&studio, cheek, Vec3::X) - 0.003);
            drag(&mut studio, &front, at, at - Vec3::X * 0.02);
            assert!(rim(&studio) < 0.0, "{}", rim(&studio));
        }
        assert_eq!(lower(&studio), below, "the rest of the neck stays");
        let (_, contour, _) = studio.skin_places("neck").unwrap();
        let least = contour.numbers().iter().copied().fold(1.0, f32::min);
        assert!(least > 0.2, "nothing is crushed: {least}");
        for _ in 0..3 {
            studio.undo();
        }
        assert_eq!(text(&studio), before);
    }

    #[test]
    fn the_end_of_a_head_goes_in_as_far_as_it_is_pushed() {
        let (_, path) = torso("crown");
        let beast = "
            creature Beast { anatomy {
              spline neck {
                points = [(0, 0, 0), (0, 0.3, 0)]
                radius = [0.05, 0.04]
              }
              bone snout {
                parent = neck.points[1]
                points = [(0, 0, 0), (0, 0, 0.4)]
                radius = 0.01
              }
              head face { parent = snout.points[1] }
              eye eye_left {
                parent = snout.points[0.2]
                toward = (1, 0, 0.3)
                size   = 0.012
              }
              bone horn_left {
                parent = snout.points[0.2]
                points = [(0.03, 0.07, 0), (0.03, 0.15, 0)]
                radius = 0.01
              }
            } }";
        std::fs::write(&path, beast).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let horn = |studio: &Studio| {
            studio.handles()[studio.handle_named("horn_left.0").unwrap()].position
        };
        let nose = |studio: &Studio| {
            let head = &studio.flesh().heads()[0];
            head.posed.outside(Vec3::Z).z
        };
        let before = text(&studio);
        let (eye, from) = (studio.flesh().eyes()[0].center, nose(&studio));
        let bare = |studio: &Studio| {
            let bared = studio.bared(&studio.flesh().heads()[0], None).unwrap();
            bared.into_iter().fold(f32::MIN, f32::max)
        };
        let (root, least) = (horn(&studio), bare(&studio));
        let side = look(&studio, std::f32::consts::FRAC_PI_2);
        studio.shape_spot(true);
        let tip = Vec3::new(0.0, 0.3, from - 0.002);
        drag(&mut studio, &side, tip, tip - Vec3::Z * 0.1);
        let gone = from - nose(&studio);
        assert!((gone - 0.1).abs() < 0.01, "{gone}");
        let now = studio.flesh().eyes()[0].center;
        assert!(now.distance(eye) < 0.004, "{eye} {now}");
        assert!(
            horn(&studio).distance(root) < 0.004,
            "{root} {}",
            horn(&studio)
        );
        // The bone does not come out any further.
        assert!(bare(&studio) < least + 1e-3, "{least} {}", bare(&studio));
        studio.undo();
        assert_eq!(text(&studio), before);
    }

    #[test]
    fn a_nose_goes_along_with_the_snout_that_it_lies_on() {
        let (_, path) = torso("noses");
        let beast = "
            creature Beast { anatomy {
              spline neck {
                points = [(0, 0, 0), (0, 0.3, 0)]
                radius = [0.05, 0.04]
              }
              bone snout {
                parent = neck.points[1]
                points = [(0, 0, 0), (0, 0, 0.3)]
                radius = 0.02
              }
              head face {
                parent = snout.points[1]
                overhang = [0.1, 0.02]
              }
              bone nose {
                parent = snout.points[0]
                points = [(0, 0.075, 0.12), (0, 0.075, 0.15), (0, 0.075, 0.18)]
                radius = 0.01
              }
            } }";
        std::fs::write(&path, beast).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        // The bone inside is round at its end too, and comes out ahead first.
        let bared = studio.bared(&studio.flesh().heads()[0], None).unwrap();
        assert!(bared.iter().any(|out| *out > 0.0));
        let before = text(&studio);
        let side = look(&studio, std::f32::consts::FRAC_PI_2);
        let above_skin = |studio: &Studio| {
            [0, 1, 2].map(|i| {
                let joint = studio.armature.find(&format!("nose.{i}")).unwrap();
                let at = studio.armature.joint_at_rest(joint).position;
                (studio.flesh().heads()[0].distance(at).value, at.y)
            })
        };
        let was = above_skin(&studio);
        studio.shape_spot(true);
        let above = Vec3::new(0.0, 0.3, 0.2);
        let from = above + Vec3::Y * (skin(&studio, above, Vec3::Y) - 0.003);
        drag(&mut studio, &side, from, from + Vec3::Y * 0.05);
        let now = above_skin(&studio);
        for (was, now) in was.into_iter().zip(now) {
            assert!((was.0 - now.0).abs() < 0.008, "{was:?} {now:?}");
        }
        // The end that is nearer to the hand goes further.
        let [back, .., tip] = [0, 1, 2].map(|i| now[i].1 - was[i].1);
        assert!(back > 0.005 && tip > back + 0.005, "{back} {tip}");
        studio.undo();
        assert_eq!(text(&studio), before);
    }

    #[test]
    fn a_bone_does_not_come_out_of_a_head_that_is_pushed_in() {
        let (_, path) = torso("brows");
        let beast = "
            creature Beast { anatomy {
              spline neck {
                points = [(0, 0, 0), (0, 0.3, 0)]
                radius = [0.05, 0.04]
              }
              bone snout {
                parent = neck.points[1]
                points = [(0, 0, 0), (0, 0, 0.3)]
                radius = 0.035
              }
              head face { parent = snout.points[1] }
              bone horn_left {
                parent = snout.points[0.75]
                points = [(0.03, 0.05, 0), (0.03, 0.15, 0)]
                radius = 0.01
              }
            } }";
        std::fs::write(&path, beast).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let before = text(&studio);
        let side = look(&studio, std::f32::consts::FRAC_PI_2);
        let horn = |studio: &Studio| {
            let ends = [0, 1].map(|i| {
                let joint = studio.armature.find(&format!("horn_left.{i}"));
                studio.armature.joint_at_rest(joint.unwrap()).position
            });
            let field = studio.armature.compile().unwrap();
            (field.heads()[0].distance(ends[0]).value, ends[1] - ends[0])
        };
        let (above_skin, long) = horn(&studio);
        studio.shape_spot(true);
        let above = Vec3::new(0.0, 0.3, 0.29);
        let from = above + Vec3::Y * (skin(&studio, above, Vec3::Y) - 0.003);
        for _ in 0..4 {
            let at = above + Vec3::Y * (skin(&studio, above, Vec3::Y) - 0.003);
            drag(&mut studio, &side, at, at - Vec3::Y * 0.03);
        }
        let now = skin(&studio, above, Vec3::Y);
        assert!(now < from.y - above.y - 0.01, "{now}");
        // All that is there is the head's own skin.
        let top = above + Vec3::Y * now;
        let own = studio.flesh().heads()[0].distance(top).value;
        assert!(own.abs() < 0.004, "{own}");
        // A horn stays on it, as long as it was.
        let (now, as_long) = horn(&studio);
        assert!((now - above_skin).abs() < 0.006, "{above_skin} {now}");
        assert!(as_long.distance(long) < 1e-3);
        // A slider sets how softly it runs into the neck, as one step to undo.
        let pushed = text(&studio);
        for soft in [0.02, 0.05] {
            studio.set_shape_dial(1, soft);
        }
        studio.release_shape();
        assert_eq!(studio.armature.heads()[0].softness, 0.05);
        assert!(text(&studio).contains("softness = 0.05"));
        studio.undo();
        assert_eq!(text(&studio), pushed);
        for _ in 0..4 {
            studio.undo();
        }
        assert_eq!(text(&studio), before);
    }

    #[test]
    fn a_new_head_on_a_thick_neck_is_pulled_out_of_it() {
        let (_, path) = torso("skulls");
        let beast = "
            creature Beast { anatomy {
              spline neck {
                points = [(0, 0, 0), (0, 0.3, 0)]
                radius = [0.09, 0.09]
              }
              bone snout {
                parent = neck.points[1]
                points = [(0, 0, 0), (0, 0, 0.3)]
                radius = 0.002
              }
              head face { parent = snout.points[1] }
            } }";
        std::fs::write(&path, beast).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let before = text(&studio);
        let side = look(&studio, std::f32::consts::FRAC_PI_2);

        // The top of the skull, where only the neck is seen.
        studio.shape_spot(true);
        let above = Vec3::new(0.0, 0.3, 0.04);
        let from = above + Vec3::Y * (skin(&studio, above, Vec3::Y) - 0.003);
        drag(&mut studio, &side, from, from + Vec3::Y * 0.04);
        let up = skin(&studio, above, Vec3::Y);
        assert!((up - (from - above).y - 0.04).abs() < 0.012, "{from} {up}");
        studio.undo();
        assert_eq!(text(&studio), before);

        // The nose is pulled forward. Where the bone inside melted into it, it was a bit
        // longer than the head itself.
        let nose = |studio: &Studio| skin(studio, Vec3::Y * 0.3, Vec3::Z);
        let was = nose(&studio);
        let from = Vec3::new(0.0, 0.3, was - 0.003);
        drag(&mut studio, &side, from, from + Vec3::Z * 0.06);
        assert!(
            (nose(&studio) - was - 0.06).abs() < 0.015,
            "{was} {}",
            nose(&studio)
        );
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!((nose(&again) - nose(&studio)).abs() < 1e-3);
        studio.undo();
        assert_eq!(text(&studio), before);

        // The side of the snout goes along when it is pulled that way, and gets no wider.
        let beside = |studio: &Studio| skin(studio, Vec3::new(0.0, 0.3, 0.24), Vec3::X);
        let was = [nose(&studio), beside(&studio)];
        let from = Vec3::new(was[1] - 0.003, 0.29, 0.24);
        drag(
            &mut studio,
            &side,
            from,
            from + Vec3::new(0.0, -0.006, 0.05),
        );
        let now = [nose(&studio), beside(&studio)];
        assert!(now[0] > was[0] + 0.035, "{was:?} {now:?}");
        assert!((now[1] - was[1]).abs() < 0.012, "{was:?} {now:?}");
        studio.undo();
        assert_eq!(text(&studio), before);

        // A steep brow faces forward too, but the nose is not what is pulled there.
        let middle = |z: f32| Vec3::new(0.0, 0.3, z);
        let top = |studio: &Studio, z: f32| skin(studio, middle(z), Vec3::Y);
        let brow = middle(0.13) + Vec3::Y * (top(&studio, 0.13) - 0.003);
        drag(&mut studio, &side, brow, brow + Vec3::Y * 0.08);
        let was = nose(&studio);
        let slope = (0..60).map(|i| 0.14 + 0.002 * i as f32);
        let fall = |z: &f32| top(&studio, *z) - top(&studio, *z + 0.004);
        let steep = slope.max_by(|a, b| fall(a).total_cmp(&fall(b))).unwrap();
        assert!(fall(&steep) > 0.0035, "{steep} {}", fall(&steep));
        let from = middle(steep) + Vec3::Y * (top(&studio, steep) - 0.003);
        drag(&mut studio, &side, from, from + Vec3::new(0.0, 0.04, 0.01));
        assert!(
            (nose(&studio) - was).abs() < 2e-3,
            "{was} {}",
            nose(&studio)
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_ear_grows_out_of_the_skull_and_leaves_the_neck_alone() {
        let (_, path) = torso("ears");
        let beast = "
            creature Beast { anatomy {
              spline neck {
                points = [(0, 0, 0), (0, 0.3, 0)]
                radius = [0.03, 0.03]
              }
              bone snout {
                parent = neck.points[1]
                points = [(0, 0, 0), (0, 0, 0.3)]
                radius = 0.002
              }
              head face { parent = snout.points[1] }
            } }";
        std::fs::write(&path, beast).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let places = ["neck.0", "neck.1", "snout.1"];
        let before = places.map(|name| joint(&studio, name));

        let front = look(&studio, 0.0);
        let above = Vec3::new(0.03, 0.3, 0.05);
        let crown = above + Vec3::Y * (skin(&studio, above, Vec3::Y) - 0.004);
        assert!(studio.flesh().head_at(crown).is_some());
        let [a, b] = [crown, crown + Vec3::Y * 0.12].map(|at| front.locate(at));
        assert!(studio.grab_flesh(&front, front.ray(a[0], a[1])));
        studio.pull(front.eye(), front.ray(b[0], b[1]), Follow::Limb);
        studio.drop_joint();

        assert_eq!(places.map(|name| joint(&studio, name)), before);
        let [left, right] = ["limb_left.1", "limb_right.1"].map(|name| joint(&studio, name));
        assert!((left.y - crown.y - 0.12).abs() < 0.02, "{crown} {left}");
        assert!((left * Vec3::new(-1.0, 1.0, 1.0)).distance(right) < 1e-3);
        // It is an ear, and not another neck.
        let ear = studio.armature.find("limb_left.0").unwrap();
        assert!(studio.armature.joint_at_rest(ear).radius < 0.04);

        // One from the shelf starts in the skin too, moves with the head and is as long as
        // the drag. It opens to the front.
        studio.undo();
        studio.find_pieces();
        assert!(studio.set_piece("ear"));
        assert!(studio.fan_pull(&front, a));
        studio.fan_drag(&front, b);
        assert!(studio.fan_release());
        assert_eq!(places.map(|name| joint(&studio, name)), before);
        let [root, tip] = ["ear1_left.0", "ear1_left.2"].map(|name| joint(&studio, name));
        assert!(root.distance(crown) < 0.03, "{crown} {root}");
        assert!((tip.y - crown.y - 0.12).abs() < 0.03, "{crown} {tip}");
        let root = studio.armature.find("ear1_left.0").unwrap();
        let host = studio.armature.parent_of(root).unwrap();
        assert!(studio.armature.name(host) != "neck.0");
        let cup = (rim(&studio) - tip).z;
        assert!(cup > 0.005, "{cup}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// A place near the outer rim of the left ear, seen from the front.
    fn rim(studio: &Studio) -> Vec3 {
        let web = studio.armature.webs().iter();
        let all: Vec<_> = web.map(|web| web.name.to_string()).collect();
        assert_eq!(all.len(), 4, "{all:?}");
        let [root, tip] = ["ear1_left.1", "ear1_left.2"].map(|name| joint(studio, name));
        let at = root.lerp(tip, 0.2) + Vec3::X * 0.03;
        studio.flesh().raycast(at + Vec3::Z, -Vec3::Z).unwrap()
    }

    /// How far out the skin is, seen from the middle of the body.
    fn skin(studio: &Studio, from: Vec3, way: Vec3) -> f32 {
        let hit = studio.flesh().raycast(from + way * 3.0, -way).unwrap();
        (hit - from).dot(way)
    }

    fn joint(studio: &Studio, name: &str) -> Vec3 {
        studio.handles()[studio.handle_named(name).unwrap()].position
    }

    fn text(studio: &Studio) -> String {
        studio.document.as_ref().unwrap().text()
    }

    const CHEST: Vec3 = Vec3::new(0.0, 0.42, 0.0);
    const HIPS: Vec3 = Vec3::ZERO;

    #[test]
    fn a_side_goes_wide_and_a_front_goes_deep() {
        let (mut studio, path) = torso("shape");
        let front = look(&studio, 0.0);
        let sizes = |studio: &Studio| {
            [CHEST, HIPS].map(|at| [Vec3::X, Vec3::Z].map(|way| skin(studio, at, way)))
        };
        let before = (sizes(&studio), text(&studio));
        let [[width, depth], hips] = before.0;
        assert!(width > 1.4 * depth, "{width} {depth}");

        // A click changes nothing.
        let side = CHEST + Vec3::X * 0.9 * width;
        drag(&mut studio, &front, side, side);
        assert!(!studio.can_undo());

        drag(&mut studio, &front, side, side + Vec3::X * 0.08);
        let [[wider, same], still] = sizes(&studio);
        assert!((wider - width - 0.08).abs() < 0.012, "{width} {wider}");
        assert!((same - depth).abs() < 4e-3, "{depth} {same}");
        for (now, was) in still.iter().zip(hips) {
            assert!((now - was).abs() < 4e-3, "{was} {now}");
        }
        let wide = text(&studio);

        // The same skin from the side.
        let camera = look(&studio, std::f32::consts::FRAC_PI_2);
        let belly = CHEST + Vec3::Z * 0.9 * depth;
        drag(&mut studio, &camera, belly, belly + Vec3::Z * 0.05);
        let [[same, deeper], _] = sizes(&studio);
        assert!((deeper - depth - 0.05).abs() < 0.012, "{depth} {deeper}");
        assert!((same - wider).abs() < 4e-3, "{wider} {same}");

        // Each is one step, and what is saved is what is on the table.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(sizes(&again), sizes(&studio));
        studio.undo();
        assert_eq!(text(&studio), wide);
        studio.undo();
        assert_eq!((sizes(&studio), text(&studio)), before);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn arms_stay_on_the_shoulders_of_a_body_that_grows() {
        let (mut studio, path) = torso("shape-arms");
        let front = look(&studio, 0.0);
        let shoulder = CHEST + Vec3::X * 0.17;
        let [a, b] = [shoulder, shoulder + Vec3::new(0.3, -0.05, 0.0)].map(|at| front.locate(at));
        assert!(studio.grab_flesh(&front, front.ray(a[0], a[1])));
        studio.pull(front.eye(), front.ray(b[0], b[1]), Follow::Limb);
        studio.drop_joint();
        let arms = |studio: &Studio| {
            ["limb_left.0", "limb_left.1", "limb_right.0", "limb_right.1"]
                .map(|name| joint(studio, name))
        };
        let before = arms(&studio);

        // Beside the arm, on the ribs under it.
        let ribs = Vec3::new(0.12, 0.3, 0.0);
        let [_, depth] = [Vec3::X, Vec3::Z].map(|way| skin(&studio, CHEST, way));
        drag(&mut studio, &front, ribs, ribs + Vec3::X * 0.1);
        let after = arms(&studio);
        for (was, now) in before.iter().zip(&after) {
            let out = (now - was).x * was.x.signum();
            assert!(out > 0.02, "{was} {now}");
            assert!((now - was).with_x(0.0).length() < 1e-3, "{was} {now}");
        }
        assert!((after[0].x + after[2].x).abs() < 1e-3);
        assert!((skin(&studio, CHEST, Vec3::Z) - depth).abs() < 4e-3);

        // An arm has a twin that takes the same shape.
        let [a, b] = [after[0], after[1]];
        let arm = a.lerp(b, 0.7);
        drag(&mut studio, &front, arm, arm + Vec3::Y * 0.05);
        let shape = |name: &str| {
            let joint = studio.armature.find(name).unwrap();
            let radius = studio.armature.joint_at_rest(joint).radius;
            (radius, studio.armature.aspect(joint))
        };
        assert_ne!(shape("limb_left.1").1, 1.0);
        assert_eq!(shape("limb_left.1"), shape("limb_right.1"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_muscled_limb_swells_as_far_as_it_is_pulled_and_where() {
        let mut studio = crate::shelf::Creature::demo().studio;
        let camera = look(&studio, 0.0);
        let [from, to] = ["arm.0", "arm.1"].map(|name| joint(&studio, name));
        let across = (to - from).cross(camera.axes()[2]).normalize();
        let thick = |studio: &Studio| {
            let shoulder = studio.armature.find("arm.0").unwrap();
            studio.armature.joint_at_rest(shoulder).radius
        };
        let shoulder = thick(&studio);
        for (along, side) in [(0.3, 1.0), (0.3, -1.0), (0.6, 1.0), (0.6, -1.0)] {
            let across = across * side;
            let at = from.lerp(to, along);
            // The ends are left out, since other limbs and the body lie there.
            let places = [0.3, 0.45, 0.6].map(|along| from.lerp(to, along));
            let all = |studio: &Studio| places.map(|at| skin(studio, at, across));
            let (before, was) = (all(&studio), skin(&studio, at, across));
            let hold = at + across * was * 0.9;
            drag(&mut studio, &camera, hold, hold + across * 0.05);
            let moved = skin(&studio, at, across) - was;
            assert!((0.035..0.07).contains(&moved), "{along} {side}: {moved}");
            for (before, after) in before.into_iter().zip(all(&studio)) {
                assert!(after < before * 2.1, "{along} {side}: {before} {after}");
            }
            let grown = thick(&studio) / shoulder;
            assert!(grown < 1.35, "{along} {side}: the shoulder grew to {grown}");
            studio.undo();
        }
    }

    #[test]
    fn a_ball_and_the_demo_arm_can_be_shaped_too() {
        let arm = crate::clawed_arm();
        let mut demo = Studio::new(arm);
        let camera = look(&demo, 0.0);
        let (from, to) = (joint(&demo, "shoulder"), joint(&demo, "elbow"));
        let middle = from.lerp(to, 0.5);
        let across = (to - from).cross(camera.axes()[2]).normalize();
        let before = skin(&demo, middle, across);
        drag(
            &mut demo,
            &camera,
            middle + across * 0.02,
            middle + across * 0.05,
        );
        assert!(skin(&demo, middle, across) > before + 0.01);
        demo.undo();
        assert_eq!(skin(&demo, middle, across), before);

        let path = std::env::temp_dir().join("flesh-shape-ball.flesh");
        let mut ball = Studio::open(Document::create(&path).unwrap()).unwrap();
        let camera = look(&ball, 0.0);
        drag(&mut ball, &camera, Vec3::X * 0.1, Vec3::X * 0.15);
        let sides = [Vec3::X, Vec3::Y, Vec3::Z].map(|way| skin(&ball, Vec3::ZERO, way));
        assert!(
            sides.iter().all(|side| (side - 0.2).abs() < 0.01),
            "{sides:?}"
        );
    }
}
