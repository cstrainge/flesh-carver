//! Fans: hands, paws, hoofs, fins, wings and heads, pulled out of the body in one drag.
//!
//! They are all the same thing, some limbs side by side with skin between them. Once a
//! fan is there, its limbs and its skin are like any others. The studio only remembers
//! how it made each one, and as long as nobody has changed it by other means, it can
//! still be tuned.

use std::sync::Arc;

use flesh_creature::{Document, Fan, FanNames, FanSide, FanSkin, Ray};
use flesh_kernel::{
    Armature, Bone, Field, Head, Hook, Joint, Pose, Quat, Side, Vec3, Web, WebPanel, mirrored,
    mirrored_turn, twin_name,
};

use super::{Body, Change, Studio, own_points};
use crate::{Dial, OrbitCamera};

/// What a new fan starts out as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FanKind {
    #[default]
    Hand,
    Paw,
    Hoof,
    Fin,
    Wing,
    Head,
}

/// The most bones side by side, and the most joints in each.
const MOST_RAYS: usize = 12;
const MOST_BONES: usize = 4;
/// The widest that a fan spreads, in radians.
const WIDEST: f32 = 3.6;
/// How far the shortest one sticks out, relative to how thick the body is there.
const SHORTEST: f32 = 0.1;
/// How broadly the bones melt into the body, relative to their thickness.
const SOFTNESS: f32 = 0.7;
/// How far from the middle of the body it can lean and still count as in the middle.
const CENTERED: f32 = 0.3;
/// How far a bone can be off from where the studio put it, in meters.
const SLACK: f32 = 5e-4;
/// Skin up to here is the flesh of a palm. Further out it gets thin.
const PALM: f32 = 0.42;
/// How thick a palm is, relative to the bones in it.
const MEAT: f32 = 0.8;
/// How far the wheel turns for one bone more or less.
const NOTCH: f32 = 0.09;

/// The shape of a fan, whatever its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    rays: usize,
    bones: usize,
    /// The angle from the first ray to the last.
    spread: f32,
    /// How thick they are at the start, relative to the length.
    thick: f32,
    /// How thick they are at the end, relative to the start.
    taper: f32,
    /// How much shorter the outer ones are.
    round: f32,
    /// How much longer the first one is than the last, or shorter below zero.
    slant: f32,
    /// How far apart the outer ones start, relative to the length.
    root: f32,
    /// How far out the skin goes. There is none at 0.
    pub(super) skin: f32,
    /// How hollow its edge is.
    hollow: f32,
    /// Whether there is a head on each bone.
    has_heads: bool,
}

impl FanKind {
    pub const ALL: [Self; 6] = [
        Self::Hand,
        Self::Paw,
        Self::Hoof,
        Self::Fin,
        Self::Wing,
        Self::Head,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hand => "Hand",
            Self::Paw => "Paw",
            Self::Hoof => "Hoof",
            Self::Fin => "Fin",
            Self::Wing => "Wing",
            Self::Head => "Head",
        }
    }

    pub(super) fn shape(self) -> Shape {
        match self {
            Self::Hand => Shape {
                rays: 5,
                bones: 3,
                spread: 0.75,
                thick: 0.115,
                taper: 0.7,
                round: 0.2,
                slant: 0.0,
                root: 0.46,
                skin: PALM,
                hollow: 0.15,
                has_heads: false,
            },
            Self::Paw => Shape {
                rays: 4,
                bones: 2,
                spread: 0.7,
                thick: 0.22,
                taper: 0.95,
                round: 0.2,
                slant: 0.0,
                root: 0.7,
                skin: PALM,
                hollow: 0.15,
                has_heads: false,
            },
            Self::Hoof => Shape {
                rays: 2,
                bones: 1,
                spread: 0.12,
                thick: 0.32,
                taper: 1.2,
                round: 0.0,
                slant: 0.0,
                root: 0.5,
                skin: 0.0,
                hollow: 0.5,
                has_heads: false,
            },
            Self::Fin => Shape {
                rays: 9,
                bones: 2,
                spread: 1.5,
                thick: 0.032,
                taper: 0.35,
                round: 0.12,
                slant: 0.3,
                root: 0.4,
                skin: 0.96,
                hollow: 0.12,
                has_heads: false,
            },
            Self::Wing => Shape {
                rays: 4,
                bones: 2,
                spread: 1.9,
                thick: 0.035,
                taper: 0.4,
                round: 0.0,
                slant: 0.35,
                root: 0.1,
                skin: 0.98,
                hollow: 0.45,
                has_heads: false,
            },
            Self::Head => Shape {
                rays: 1,
                bones: 1,
                spread: 0.9,
                thick: 0.08,
                taper: 0.5,
                round: 0.0,
                slant: 0.0,
                root: 0.3,
                skin: 0.0,
                hollow: 0.0,
                has_heads: true,
            },
        }
    }
}

/// The joint that something grows from, and the next one with how far toward that, if it is
/// on the side of a bone.
type Home = (Arc<str>, Option<(Arc<str>, f32)>);

/// Where a fan is, on the resting body.
#[derive(Clone, Debug)]
struct Seat {
    /// The joint it grows from, and the one after that if it is on the side of a bone.
    from: Arc<str>,
    toward: Option<(Arc<str>, f32)>,
    center: Vec3,
    /// The way that the middle of it points.
    out: Vec3,
    /// It is spread out around this.
    axis: Vec3,
    /// How thick the body is there.
    thick: f32,
}

/// How a ray was pulled away from its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Nudge {
    turn: Quat,
    pub(super) stretch: f32,
}

const STILL: Nudge = Nudge {
    turn: Quat::IDENTITY,
    stretch: 1.0,
};

/// How a fan is made.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub(super) shape: Shape,
    seat: Seat,
    length: f32,
    /// By ray. Those past the end are in their places.
    pub(super) nudges: Vec<Nudge>,
}

/// How a fan goes with the other side of the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Halves {
    Alone,
    /// There is another one on the other side.
    Twins(Side),
    /// It is spread across the middle, and is its own mirror image.
    Across(Side),
}

/// A fan that was made here.
#[derive(Clone, Debug)]
pub(super) struct Made {
    pub(super) plan: Plan,
    pub(super) halves: Halves,
    pub(super) names: FanNames,
    twins: FanNames,
}

/// A fan in the hand.
pub(super) struct FanGrab {
    before: Body,
    /// The body without the fan, and its flesh at rest.
    bare: Body,
    flesh: Field,
    /// `None` until it is out of the body.
    plan: Option<Plan>,
    /// The parts that it replaces.
    old: [FanNames; 2],
    work: Work,
    /// What the wheel has turned and nothing has come of yet.
    wheel: f32,
    /// Whether anything was done with it.
    has_moved: bool,
}

enum Work {
    /// It comes out of the body.
    Pull {
        seat: Seat,
        /// Where it starts in the pose, and the plane that the pointer moves in.
        center: Vec3,
        facing: Vec3,
        shape: Shape,
    },
    /// One of its bones swings.
    Swing { ray: usize, hold: Hold },
    /// Its skin goes further out, or not as far.
    Skin { rays: [usize; 2], hold: Hold },
    /// A slider changes it.
    Tune,
}

/// What a hand on part of a fan holds.
struct Hold {
    /// Where it was put down in the pose, and the way the camera faced.
    from: Vec3,
    facing: Vec3,
    /// The joint that the bone in hand starts from.
    base: Arc<str>,
    /// Whether that is on the other side.
    is_twin: bool,
    /// From there to the hand on the resting body, seen from the first side.
    arm: Vec3,
    plan: Plan,
}

impl Hold {
    fn new(
        studio: &Studio,
        (hit, facing): (Vec3, Vec3),
        base: Arc<str>,
        is_twin: bool,
        plan: Plan,
    ) -> Option<Self> {
        let mut hold = Self {
            from: hit,
            facing,
            base,
            is_twin,
            arm: Vec3::ZERO,
            plan,
        };
        hold.arm = hold.arm_to(&studio.armature, &studio.pose, hit)?;
        Some(hold)
    }

    fn arm_to(&self, body: &Armature, pose: &Pose, to: Vec3) -> Option<Vec3> {
        let base = body.find(&self.base)?;
        let arm = body.rest_beyond(pose, base, to) - body.joint_at_rest(base).position;
        Some(if self.is_twin { mirrored(arm) } else { arm })
    }

    /// The arm that reaches to the pointer.
    fn moved(
        &self,
        studio: &Studio,
        body: &Armature,
        camera: &OrbitCamera,
        to: [f32; 2],
    ) -> Option<Vec3> {
        let p = under(camera, to, self.from, self.facing)?;
        self.arm_to(body, &studio.pose, p)
    }
}

/// Where the pointer is on a plane.
fn under(camera: &OrbitCamera, at: [f32; 2], from: Vec3, facing: Vec3) -> Option<Vec3> {
    let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
    let t = (from - eye).dot(facing) / ray.dot(facing);
    (t.is_finite() && t > 0.0).then(|| eye + ray * t)
}

impl Studio {
    /// The fan in hand, or the one that was in hand last. `None` if something else has
    /// changed it since.
    fn made(&self) -> Option<&Made> {
        if self.fan_is_next {
            return None;
        }
        self.fans
            .iter()
            .rev()
            .find(|made| made.is_as_made(&self.armature))
    }

    /// The same for the panels. They ask all the time, so this only looks again after a
    /// change.
    fn fan_to_tune(&self) -> Option<&Plan> {
        if self.fan_is_next {
            return None;
        }
        let now = [self.changes.len(), self.undone.len(), self.fans.len()];
        let (then, found) = self.fan_found.get();
        let found = if then == Some(now) {
            found
        } else {
            let mut fans = self.fans.iter();
            let found = fans.rposition(|made| made.is_as_made(&self.armature));
            self.fan_found.set((Some(now), found));
            found
        };
        Some(&self.fans[found?].plan)
    }

    /// Whether a ray hits a fan that was made here.
    pub fn is_on_fan(&self, origin: Vec3, ray: Vec3) -> bool {
        let Some(hit) = self.flesh.raycast(origin, ray) else {
            return false;
        };
        let has = |names: &[String], name: &str| names.iter().any(|own| own == name);
        let mut fans = self.fans.iter().flat_map(|made| [&made.names, &made.twins]);
        if let Some(web) = self.flesh.web_at(hit) {
            return fans.any(|names| has(&names.webs, &web.web));
        }
        let limb = self.limb_at(hit);
        limb.is_some_and(|limb| fans.any(|names| has(&names.rays, &limb)))
    }

    /// The limb whose flesh is nearest.
    fn limb_at(&self, p: Vec3) -> Option<String> {
        let away = |part: &flesh_kernel::Part| part.posed.distance(p).value;
        let parts = self.flesh.parts().iter();
        let nearest = parts.min_by(|a, b| away(a).total_cmp(&away(b)))?;
        Some(nearest.name.split_once('.')?.0.to_owned())
    }

    /// The fan that these flesh or skin belong to: which of its bones or webs it is, and
    /// whether it is on the twin's side.
    fn made_of<'a>(&'a self, name: &str, is_skin: bool) -> Option<(&'a Made, usize, bool)> {
        self.fans.iter().rev().find_map(|made| {
            let find = |names: &FanNames| {
                let names = if is_skin { &names.webs } else { &names.rays };
                names.iter().position(|own| own == name)
            };
            let (i, is_twin) = match find(&made.names) {
                Some(i) => (i, false),
                None => (find(&made.twins)?, true),
            };
            made.is_as_made(&self.armature)
                .then_some((made, i, is_twin))
        })
    }

    /// Takes hold of a fan here: by a bone, to pull that one away from the rest, or by its
    /// skin, to pull that further out. On any other flesh a new fan starts. Returns false
    /// if there is nothing here.
    pub fn fan_press(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let ray = camera.ray(at[0], at[1]);
        let Some(hit) = self.flesh.raycast(camera.eye(), ray) else {
            return false;
        };
        let [_, _, facing] = camera.axes();
        // On a head that is there, anything but another head is something new.
        let is_new = self.fan_kind != FanKind::Head && self.flesh.head_at(hit).is_some();
        let grabbed = (!is_new)
            .then(|| self.grab_fan(hit, facing))
            .flatten()
            .or_else(|| self.start_fan(hit, facing));
        self.fan_grab = grabbed;
        self.fan_grab.is_some()
    }

    /// The nose of the head under a ray, if a pull there is to aim that head and it cannot
    /// be made anew. That is so once it has eyes, or when it comes from a file.
    pub fn nose_under(&self, origin: Vec3, ray: Vec3) -> Option<usize> {
        let hit = self.flesh.raycast(origin, ray)?;
        let head = self.flesh.head_at(hit)?;
        let is_as_made = || {
            let limb = self.limb_at(hit);
            limb.is_some_and(|limb| self.made_of(&limb, false).is_some())
        };
        (self.fan_kind == FanKind::Head && !is_as_made())
            .then(|| self.handle_named(&head.home))
            .flatten()
    }

    /// Selects the hand or fin under a ray, to tune it. Returns false if there is none, or
    /// if something else has changed it since it was made.
    pub fn pick_fan(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let made = self.flesh.raycast(origin, ray).and_then(|hit| {
            let web = self.flesh.web_at(hit);
            let (made, ..) = match web {
                Some(web) => self.made_of(&web.web, true)?,
                None => self.made_of(&self.limb_at(hit)?, false)?,
            };
            Some(made.clone())
        });
        let Some(made) = made else {
            return false;
        };
        self.fans.push(made);
        self.fan_is_next = false;
        true
    }

    fn grab_fan(&self, hit: Vec3, facing: Vec3) -> Option<FanGrab> {
        // With the mirror off, each side is on its own.
        let own = |made: &Made, is_twin: bool| match self.mirror {
            true => Some((made.clone(), is_twin)),
            false => Some((made.alone(&self.armature, is_twin)?, false)),
        };
        let (made, work) = if let Some(web) = self.flesh.web_at(hit) {
            let (made, i, is_twin) = self.made_of(&web.web, true)?;
            let (made, is_twin) = own(made, is_twin)?;
            let names = if is_twin { &made.twins } else { &made.names };
            let base = format!("{}.0", names.rays[i]).into();
            let hold = Hold::new(self, (hit, facing), base, is_twin, made.plan.clone())?;
            let rays = [i, i + 1];
            (made, Work::Skin { rays, hold })
        } else {
            let limb = self.limb_at(hit)?;
            let (made, ray, is_twin) = self.made_of(&limb, false)?;
            let (made, is_twin) = own(made, is_twin)?;
            let base = format!("{limb}.0").into();
            let hold = Hold::new(self, (hit, facing), base, is_twin, made.plan.clone())?;
            (made, Work::Swing { ray, hold })
        };
        self.hold_fan(&made, work)
    }

    /// Takes a fan off the body, to put it back changed.
    fn hold_fan(&self, made: &Made, work: Work) -> Option<FanGrab> {
        let before = self.body();
        let mut bare = before.armature.clone();
        for name in made.names.rays.iter().chain(&made.twins.rays) {
            bare.remove(bare.find(&format!("{name}.1"))?);
        }
        Some(FanGrab {
            flesh: bare.compile().ok()?,
            bare: before.moved_to(bare),
            before,
            plan: Some(made.plan.clone()),
            old: [made.names.clone(), made.twins.clone()],
            work,
            wheel: 0.0,
            has_moved: false,
        })
    }

    /// How far out of the middle a fan starts that is pulled from the flank of the body.
    fn fan_flank(
        &self,
        end: flesh_kernel::JointId,
        bone: &flesh_kernel::TaperedCapsule,
        on_bone: Vec3,
        hit: Vec3,
        facing: Vec3,
    ) -> Vec3 {
        let way = self.flank(end, bone, on_bone, hit, facing);
        // A back has one fin, often pulled from a little below its edge, and a body has one
        // head in front.
        let is_low = |way: &Vec3| hit.y - on_bone.y < 0.4 * way.length();
        let way = way.filter(|way| self.fan_kind != FanKind::Head && is_low(way));
        way.map_or(Vec3::ZERO, |way| 0.6 * way)
    }

    fn start_fan(&self, hit: Vec3, facing: Vec3) -> Option<FanGrab> {
        let weights = self.flesh.weights(hit, 0.0);
        let bones = weights
            .into_iter()
            .filter_map(|(part, weight)| Some((part, self.armature.find(&part.name)?, weight)));
        let (part, end, _) = bones.max_by(|a, b| a.2.total_cmp(&b.2))?;
        let bone = &part.posed;
        let t = bone.coords(hit).t.clamp(0.0, 1.0);
        let [a, b] = bone.radii();
        let thick = a + (b - a) * t;
        let on_bone = bone.start().lerp(bone.end(), t);
        let near_end = on_bone.distance(bone.end()) < (0.9 * b).max(0.15 * bone.length());
        let name = |joint| Arc::<str>::from(self.armature.name(joint));
        let parent = self.armature.parent_of(end);
        let is_tip = self.armature.is_tip(end) && near_end;
        let (from, toward, center) = match parent {
            Some(parent) if !is_tip && !self.armature.is_sprout(end) => {
                // At the side of a wide body and not in its middle.
                let aside = hit - on_bone;
                let aside = aside - facing * aside.dot(facing);
                let aside = aside.clamp_length_max(0.6 * thick);
                let aside = aside + self.fan_flank(end, &bone, on_bone, hit, facing);
                // Wings and fins lie on the skin. From the side they belong in the middle or
                // on the flank, and that is settled already.
                let lies = self.fan_shape.skin > PALM && facing.x.abs() < 0.7;
                let center = if lies { hit } else { on_bone + aside };
                (parent, Some((name(end), t)), center)
            }
            // The end of a tail or a limb. A ball of clay has nothing but its root.
            _ if end != Armature::ROOT => (end, None, bone.end()),
            _ => {
                let aside = self.fan_flank(end, &bone, bone.end(), hit, facing);
                (end, None, bone.end() + aside)
            }
        };
        let seat = Seat {
            from: name(from),
            toward,
            center: self.armature.rest_beyond(&self.pose, from, center),
            out: Vec3::ZERO,
            axis: Vec3::ZERO,
            thick,
        };
        Some(FanGrab {
            before: self.body(),
            bare: self.body(),
            flesh: self.armature.compile().ok()?,
            plan: None,
            old: Default::default(),
            work: Work::Pull {
                seat,
                center,
                facing,
                shape: self.fan_shape,
            },
            wheel: 0.0,
            has_moved: false,
        })
    }

    /// Brings what is in hand to the pointer.
    pub fn fan_drag(&mut self, camera: &OrbitCamera, to: [f32; 2]) {
        let Some(mut grab) = self.fan_grab.take() else {
            return;
        };
        let bare = &grab.bare.armature;
        match &mut grab.work {
            Work::Pull {
                seat,
                center,
                facing,
                shape,
            } => {
                let Some(from) = bare.find(&seat.from) else {
                    return;
                };
                let pulled = under(camera, to, *center, *facing).unwrap_or(*center);
                let rest = |p: Vec3| bare.rest_beyond(&self.pose, from, p);
                let start = rest(*center);
                let arm = rest(pulled) - start;
                let length = arm.length();
                // Not while it is still all inside.
                let is_out = grab.flesh.distance(start + arm).value > SHORTEST * seat.thick;
                grab.plan = is_out.then(|| {
                    let axis = (rest(*center - *facing) - start).normalize_or(Vec3::Z);
                    let seat = Seat {
                        out: arm / length,
                        axis,
                        ..seat.clone()
                    };
                    Plan {
                        shape: *shape,
                        seat,
                        length,
                        nudges: Vec::new(),
                    }
                });
                if let Some(plan) = &mut grab.plan {
                    let halves = plan.settle(bare, self.mirror);
                    if self.fan_kind == FanKind::Hand {
                        plan.give_thumb(bare, halves);
                    }
                }
            }
            Work::Swing { ray, hold } => {
                // It is not on the bare body, but on the one it was taken from.
                if let Some(arm) = hold.moved(self, &grab.before.armature, camera, to) {
                    let mut plan = hold.plan.clone();
                    let halves = plan.settle(bare, self.mirror);
                    plan.swing(*ray, [hold.arm, arm], halves);
                    grab.plan = Some(plan);
                }
            }
            Work::Skin { rays, hold } => {
                if let Some(arm) = hold.moved(self, &grab.before.armature, camera, to) {
                    let mut plan = hold.plan.clone();
                    let far = |arm: Vec3| {
                        let far = rays.map(|i| {
                            let (way, length) = plan.way(i, false);
                            arm.dot(way) / length
                        });
                        0.5 * (far[0] + far[1])
                    };
                    let skin = plan.shape.skin + far(arm) - far(hold.arm);
                    plan.shape.skin = skin.clamp(0.08, 1.0);
                    self.fan_shape.skin = plan.shape.skin;
                    grab.plan = Some(plan);
                }
            }
            Work::Tune => {}
        }
        grab.has_moved = true;
        self.show_fan(&grab);
        self.fan_grab = Some(grab);
    }

    /// Shows the body with the fan in hand, before it is in the file.
    fn show_fan(&mut self, grab: &FanGrab) {
        let body = grab.plan.as_ref().and_then(|plan| {
            let mut plan = plan.clone();
            let halves = plan.settle(&grab.bare.armature, self.mirror);
            build(&grab.bare, &grab.flesh, &plan, halves, &grab.old)
        });
        let body = body.map_or_else(|| grab.bare.clone(), |(body, ..)| body);
        self.pose = self.pose.carried(&self.armature, &body.armature);
        self.set_body(body);
        self.repose();
    }

    /// Gives the fan that is being pulled out more bones, or fewer.
    pub fn fan_wheel(&mut self, amount: f32) {
        let Some(mut grab) = self.fan_grab.take() else {
            return;
        };
        grab.wheel += amount;
        if let Work::Pull { shape, .. } = &mut grab.work
            && grab.wheel.abs() >= NOTCH
        {
            shape.rays = if grab.wheel > 0.0 {
                (shape.rays + 1).min(MOST_RAYS)
            } else {
                (shape.rays - 1).max(1)
            };
            grab.wheel = 0.0;
            self.fan_shape.rays = shape.rays;
            if let Some(plan) = &mut grab.plan {
                plan.recount(shape.rays);
            }
        }
        self.show_fan(&grab);
        self.fan_grab = Some(grab);
    }

    /// Lets go of a fan. Returns false if a new one never got out of the body, or if
    /// something in the creature's file keeps it from being there.
    pub fn fan_release(&mut self) -> bool {
        let Some(grab) = self.fan_grab.take() else {
            return true;
        };
        if !grab.has_moved {
            // A click picks it, to tune it.
            let is_new = grab.plan.is_none();
            let made = self.fans.iter().rposition(|made| made.names == grab.old[0]);
            if let Some(made) = made.filter(|_| !is_new) {
                let made = self.fans[made].clone();
                self.fans.push(made);
                self.fan_is_next = false;
            }
            return !is_new;
        }
        let pose = self.pose.carried(&self.armature, &grab.before.armature);
        let kept = grab.plan.as_ref().and_then(|plan| {
            let mut plan = plan.clone();
            let halves = plan.settle(&grab.bare.armature, self.mirror);
            let (body, fans, names) = build(&grab.bare, &grab.flesh, &plan, halves, &grab.old)?;
            let (body, names) = match &mut self.document {
                Some(document) => write(document, &fans, halves, &grab.old)?,
                None => (body, names),
            };
            let [names, twins] = names;
            Some((
                body,
                Made {
                    plan,
                    halves,
                    names,
                    twins,
                },
            ))
        });
        let Some((body, made)) = kept else {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            self.pose = pose;
            self.set_body(grab.before);
            self.repose();
            return false;
        };
        if let Some(document) = &mut self.document {
            document.release();
        }
        self.pose = self.pose.carried(&self.armature, &body.armature);
        let change = Change::Bones(grab.before, pose, self.strokes.clone());
        self.changes.push((self.strokes.len(), change));
        self.undone.clear();
        // What was the other side of it can still be tuned, on its own.
        let other = self.fans.iter().rev().find_map(|fan| {
            let is_twin = [&fan.names, &fan.twins]
                .into_iter()
                .position(|names| !names.rays.is_empty() && *names == grab.old[0])?
                == 1;
            let is_left = made.twins.rays.is_empty() && !fan.twins.rays.is_empty();
            is_left.then(|| fan.alone(&self.armature, !is_twin))?
        });
        self.set_body(body);
        self.fans.extend(other);
        self.fans.push(made);
        self.fan_is_next = false;
        if let Ok(flesh) = self.armature.compile_posed(&self.pose) {
            for scar in self.strokes.iter_mut().flatten() {
                scar.prune(&flesh);
            }
        }
        self.repose();
        true
    }

    pub fn fan_kind(&self) -> FanKind {
        self.fan_kind
    }

    /// Picks what the next fan is. Those that are there stay what they are.
    pub fn set_fan_kind(&mut self, kind: FanKind) {
        self.fan_kind = kind;
        self.fan_shape = kind.shape();
        self.fan_is_next = true;
    }

    fn tune_fan(&mut self, change: impl FnOnce(&mut Plan)) {
        if self.fan_grab.is_none() {
            let made = self.made().and_then(|made| match self.mirror {
                true => Some(made.clone()),
                false => made.alone(&self.armature, false),
            });
            self.fan_grab = made.and_then(|made| self.hold_fan(&made, Work::Tune));
        }
        let Some(mut grab) = self.fan_grab.take() else {
            return;
        };
        if let Some(plan) = &mut grab.plan {
            change(plan);
            grab.has_moved = true;
        }
        self.show_fan(&grab);
        self.fan_grab = Some(grab);
    }

    /// What can be tuned about the fan that was in hand last, or about the next one.
    pub fn fan_dials(&self) -> Vec<Dial> {
        let plan = match &self.fan_grab {
            Some(grab) => grab.plan.as_ref(),
            None => self.fan_to_tune(),
        };
        let shape = plan.map_or(self.fan_shape, |plan| plan.shape);
        let what = if shape.has_heads { "head" } else { "bone" };
        let dial = |label: &str, value: f32, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let count = |what: &str, n: usize| match n {
            1 => format!("1 {what}"),
            n => format!("{n} {what}s"),
        };
        let mut dials = vec![
            dial(
                &count(what, shape.rays),
                shape.rays as f32,
                [1.0, MOST_RAYS as f32],
            ),
            dial("Spread", shape.spread, [0.0, WIDEST]),
            dial("Skin", shape.skin, [0.0, 1.0]),
            dial("Scalloped", shape.hollow, [0.0, 1.0]),
            dial("Thickness", shape.thick, [0.01, 0.4]),
            dial("Slant", shape.slant, [-1.0, 1.0]),
            dial(
                &count("joint", shape.bones),
                shape.bones as f32,
                [1.0, MOST_BONES as f32],
            ),
            dial("Rounded", shape.round, [0.0, 0.8]),
        ];
        if shape.has_heads {
            // The rest does not show.
            dials.truncate(2);
        }
        dials
    }

    /// Turns a dial. Finish with [`fan_release`](Self::fan_release).
    pub fn set_fan_dial(&mut self, index: usize, value: f32) {
        let turn = |shape: &mut Shape| match index {
            0 => shape.rays = (value.round() as usize).clamp(1, MOST_RAYS),
            1 => shape.spread = value,
            // A sliver of skin would look like a mistake.
            2 => shape.skin = if value < 0.06 { 0.0 } else { value },
            3 => shape.hollow = value,
            4 => shape.thick = value,
            5 => shape.slant = value,
            6 => shape.bones = (value.round() as usize).clamp(1, MOST_BONES),
            _ => shape.round = value,
        };
        turn(&mut self.fan_shape);
        self.tune_fan(|plan| {
            let mut shape = plan.shape;
            turn(&mut shape);
            plan.recount(shape.rays);
            plan.shape = shape;
        });
    }

    /// The skin between limbs that a ray hits first.
    pub fn web_under(&self, origin: Vec3, ray: Vec3) -> Option<Arc<str>> {
        let hit = self.flesh.raycast(origin, ray)?;
        self.flesh.web_at(hit).map(|web| web.web.clone())
    }

    /// Points around the edge of some skin and of its twin.
    pub fn web_edge(&self, name: &str) -> Vec<Vec3> {
        let twin = self.other(name);
        let is_it = |web: &&WebPanel| *web.web == *name || twin.as_deref() == Some(&*web.web);
        let edge = self.flesh.webs().iter().filter(is_it).flat_map(|web| {
            (0..=6)
                .map(|i| i as f32 / 6.0)
                .flat_map(|t| [[t, 1.0], [0.5, t]].map(|[u, v]| web.panel.point(u, v)))
        });
        edge.collect()
    }

    /// Takes skin off the creature. Returns false if there is none by that name, or if the
    /// creature's file inherits it.
    pub fn web_delete(&mut self, name: &str) -> bool {
        if self.armature.webs().iter().all(|web| *web.name != *name) {
            return false;
        }
        let before = self.body();
        let twin = self.other(name).filter(|twin| **twin != *name);
        if let Some(document) = &mut self.document {
            if !document.delete_web(name) {
                document.cancel();
                return false;
            }
            if let Some(twin) = &twin {
                document.also(|document| document.delete_web(twin));
            }
            document.release();
        }
        self.armature.remove_web(name);
        if let Some(twin) = &twin {
            self.armature.remove_web(twin);
        }
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
        self.repose();
        true
    }
}

impl Plan {
    /// Lines the fan up with the middle of the body if it is there, and tells how it goes
    /// with the other side.
    fn settle(&mut self, body: &Armature, mirror: bool) -> Halves {
        let seat = &mut self.seat;
        let square = |axis: Vec3, out: Vec3| {
            let axis = axis - out * axis.dot(out);
            axis.normalize_or(out.any_orthonormal_vector())
        };
        seat.axis = square(seat.axis, seat.out);
        if !mirror {
            return Halves::Alone;
        }
        let twin = |name: &str| body.twin(name);
        let hosts = [Some(&seat.from), seat.toward.as_ref().map(|(next, _)| next)];
        let hosts: Vec<_> = hosts.into_iter().flatten().collect();
        if hosts.iter().any(|host| twin(host).is_none()) {
            return Halves::Alone;
        }
        let is_middle = hosts.iter().all(|host| twin(host).as_ref() == Some(*host));
        let off = seat.center.x - body.middle();
        let is_aside = off.abs() > 0.5 * seat.thick;
        if !is_middle || is_aside || seat.out.x.abs() > CENTERED {
            let side = Side::of(&seat.from);
            let side = side.unwrap_or(Side::at(off + self.length * seat.out.x));
            return Halves::Twins(side);
        }
        seat.center.x = body.middle();
        seat.out.x = 0.0;
        seat.out = seat.out.normalize_or(Vec3::Y);
        if seat.axis.x.abs() > 0.7 {
            // All in the plane that divides the sides, like the fin on a back.
            seat.axis = Vec3::X * seat.axis.x.signum();
            for nudge in &mut self.nudges {
                let turn = Quat::from_xyzw(nudge.turn.x, 0.0, 0.0, nudge.turn.w);
                nudge.turn = turn.normalize();
            }
            return Halves::Alone;
        }
        seat.axis.x = 0.0;
        seat.axis = square(seat.axis, seat.out);
        // The first ray is the one that is turned back the furthest.
        Halves::Across(Side::at(-seat.axis.cross(seat.out).x))
    }

    /// Pulls the first or last ray aside: the one nearer the front, the top, or the middle
    /// of the body.
    fn give_thumb(&mut self, body: &Armature, halves: Halves) {
        if matches!(halves, Halves::Across(_)) || self.shape.rays < 3 {
            return;
        }
        let across = self.seat.axis.cross(self.seat.out);
        let inward = body.middle() - self.seat.center.x;
        let last = across.y + across.z + 0.5 * across.x * inward.signum() > 0.0;
        self.nudges = vec![STILL; self.shape.rays];
        let thumb = if last { self.shape.rays - 1 } else { 0 };
        let turn = if last { 0.6 } else { -0.6 };
        self.nudges[thumb] = Nudge {
            turn: Quat::from_axis_angle(self.seat.axis, turn),
            stretch: 0.72,
        };
    }

    /// Pulls a ray from where one arm points to where the other does.
    fn swing(&mut self, ray: usize, [from, to]: [Vec3; 2], halves: Halves) {
        let count = self.shape.rays;
        self.nudges.resize(self.nudges.len().max(count), STILL);
        let (Some(a), Some(b)) = (from.try_normalize(), to.try_normalize()) else {
            return;
        };
        let mut turn = Quat::from_rotation_arc(a, b);
        let mut ray = ray;
        // The first half tells for both.
        if matches!(halves, Halves::Across(_)) && ray > count - 1 - ray {
            ray = count - 1 - ray;
            turn = mirrored_turn(turn);
        }
        let nudge = &mut self.nudges[ray];
        let stretch = nudge.stretch * to.length() / from.length();
        *nudge = Nudge {
            turn: (turn * nudge.turn).normalize(),
            stretch: stretch.clamp(0.1, 6.0),
        };
    }

    /// Adds or takes away rays in the middle, so that a thumb stays one.
    fn recount(&mut self, rays: usize) {
        let had = self.shape.rays;
        self.shape.rays = rays;
        self.nudges.resize(had, STILL);
        while self.nudges.len() < rays {
            self.nudges.insert(self.nudges.len() / 2, STILL);
        }
        while self.nudges.len() > rays {
            self.nudges.remove(self.nudges.len() / 2);
        }
    }

    /// Where a ray is from one side to the other, from -0.5 to 0.5.
    fn across(&self, i: usize) -> f32 {
        match self.shape.rays {
            1 => 0.0,
            rays => i as f32 / (rays - 1) as f32 - 0.5,
        }
    }

    /// How a ray was pulled away. Of a fan across the middle, the first half tells for both.
    fn nudge(&self, i: usize, is_across: bool) -> Nudge {
        let nudge = |i: usize| self.nudges.get(i).copied().unwrap_or(STILL);
        let other = self.shape.rays - 1 - i;
        if !is_across || i < other {
            return nudge(i);
        }
        let first = nudge(other);
        Nudge {
            // One in the middle stays there.
            turn: match i == other {
                true => Quat::IDENTITY,
                false => mirrored_turn(first.turn),
            },
            ..first
        }
    }

    /// Which way a ray goes and how long it is.
    fn way(&self, i: usize, is_across: bool) -> (Vec3, f32) {
        let Shape {
            spread,
            round,
            slant,
            ..
        } = self.shape;
        let x = self.across(i);
        let Seat { out, axis, .. } = self.seat;
        let turn = Quat::from_axis_angle(axis, x * spread);
        let nudge = self.nudge(i, is_across);
        let slant = if is_across { 0.0 } else { slant };
        let long = 1.0 - round * (2.0 * x).powi(2) - slant * (x + 0.5 * slant.signum());
        let length = self.length * long.max(0.15) * nudge.stretch;
        (nudge.turn * turn * out, length)
    }

    /// The bones of the fan on the resting body.
    fn rays(&self, body: &Armature, flesh: &Field, halves: Halves) -> Vec<Ray> {
        let is_across = matches!(halves, Halves::Across(_));
        let Seat {
            center, out, axis, ..
        } = self.seat;
        let across = axis.cross(out);
        let shape = self.shape;
        // Fingers side by side have to fit on the end of an arm.
        let most = if self.seat.toward.is_some() {
            f32::INFINITY
        } else {
            1.5 * self.seat.thick
        };
        let root = (shape.root * self.length).min(most);
        let base = (shape.thick * self.length)
            .min(0.6 * self.seat.thick)
            .max(0.001);
        let rays = (0..shape.rays).map(|i| {
            let (way, length) = self.way(i, is_across);
            let start = center + across * (self.across(i) * root);
            let ((from, toward), start) = self.host(body, flesh, start, base);
            let points = (0..=shape.bones).map(|k| {
                let t = k as f32 / shape.bones as f32;
                let radius = base * (1.0 + (shape.taper - 1.0) * t);
                (start + way * length * t, radius.max(0.001))
            });
            Ray {
                from,
                toward,
                points: points.collect(),
            }
        });
        rays.collect()
    }

    /// The bone that a ray comes out of, and where. That is under the skin.
    fn host(&self, body: &Armature, flesh: &Field, start: Vec3, radius: f32) -> (Home, Vec3) {
        let seat = &self.seat;
        let mut host = (seat.from.clone(), seat.toward.clone());
        let mut inside = seat.center;
        // A long fin holds on to each bone of the back that it passes.
        if seat.toward.is_some() {
            let bones = flesh.parts().iter().filter(|part| !part.is_muscle);
            let away = |part: &flesh_kernel::Part| part.rest.distance(start).value;
            let nearest = bones.min_by(|a, b| away(a).total_cmp(&away(b)));
            if let Some(part) = nearest
                && let Some(end) = body.find(&part.name)
                && !body.is_sprout(end)
                && let Some(from) = body.parent_of(end)
            {
                let t = part.rest.coords(start).t.clamp(0.0, 1.0);
                host = (body.name(from).into(), Some((part.name.clone(), t)));
                inside = part.rest.start().lerp(part.rest.end(), t);
            }
        }
        let mut start = start;
        // In small steps, to stay close under the skin.
        for _ in 0..32 {
            if flesh.distance(start).value < -0.5 * radius {
                break;
            }
            start = start.lerp(inside, 0.08);
        }
        (host, start)
    }

    /// How thick the bones are where they start.
    fn base(&self) -> f32 {
        let most = match self.seat.toward {
            Some(_) => 0.6,
            // Two toes fill the end of a leg.
            None => (1.7 / self.shape.rays as f32).clamp(0.6, 0.9),
        };
        let base = self.shape.thick * self.length;
        base.min(most * self.seat.thick).max(0.001)
    }

    /// Which way up its heads are.
    fn heads(&self) -> Option<Vec3> {
        let out = self.seat.out;
        // The forehead of a head that looks up is at its back.
        let up = if out.y.abs() > 0.9 {
            Vec3::NEG_Z * out.y.signum()
        } else {
            Vec3::Y
        };
        self.shape.has_heads.then_some(up)
    }

    fn skin(&self) -> Option<FanSkin> {
        let shape = self.shape;
        let thin = (0.012 * self.length).clamp(0.0008, 0.05);
        let meat = (MEAT * self.base()).max(thin);
        let far = ((shape.skin - PALM) / (0.8 - PALM)).clamp(0.0, 1.0);
        (shape.skin > 0.0 && shape.rays > 1).then_some(FanSkin {
            reach: shape.skin,
            thickness: meat + (thin - meat) * far,
            hollow: shape.hollow,
        })
    }
}

/// The same bones on the other side.
fn twins(body: &Armature, rays: &[Ray]) -> Option<Vec<Ray>> {
    let place = |ray: &Ray| {
        let at = |name: &str| Some(body.joint_at_rest(body.find(name)?).position);
        let from = at(&ray.from)?;
        Some(match &ray.toward {
            Some((next, t)) => from.lerp(at(next)?, *t),
            None => from,
        })
    };
    let twins = rays.iter().map(|ray| {
        let mut twin = Ray {
            from: body.twin(&ray.from)?,
            toward: match &ray.toward {
                Some((next, t)) => Some((body.twin(next)?, *t)),
                None => None,
            },
            points: Vec::new(),
        };
        let (here, there) = (place(ray)?, place(&twin)?);
        let points = ray.points.iter();
        twin.points = points
            .map(|(p, r)| (there + mirrored(p - here), *r))
            .collect();
        Some(twin)
    });
    twins.collect()
}

/// The body with a fan and its twin, what they are, and what their parts are called.
fn build(
    bare: &Body,
    flesh: &Field,
    plan: &Plan,
    halves: Halves,
    old: &[FanNames; 2],
) -> Option<(Body, Vec<Fan>, [FanNames; 2])> {
    let rays = plan.rays(&bare.armature, flesh, halves);
    let fan = |rays| Fan {
        rays,
        softness: plan.shape.thick * plan.length * SOFTNESS,
        skin: plan.skin(),
        heads: plan.heads(),
    };
    let twin = match halves {
        Halves::Twins(_) => twins(&bare.armature, &rays),
        _ => None,
    };
    let fans: Vec<Fan> = std::iter::once(rays).chain(twin).map(fan).collect();
    let names = names(&bare.armature, plan, halves, old);
    let mut body = bare.clone();
    for (fan, names) in fans.iter().zip(&names) {
        add(&mut body, fan, names)?;
    }
    Some((body, fans, names))
}

/// Names that nothing on the body has. They stay as they are while a fan is in hand, so
/// that its scars and its pose stay with it.
fn names(body: &Armature, plan: &Plan, halves: Halves, old: &[FanNames; 2]) -> [FanNames; 2] {
    let is_free = |name: &str| {
        let ends = ["", "_left", "_right"].map(|end| format!("{name}{end}"));
        ends.iter().all(|name| {
            body.find(&format!("{name}.0")).is_none()
                && body.webs().iter().all(|web| *web.name != **name)
                && body.heads().iter().all(|head| *head.name != **name)
        })
    };
    let side = |i: usize, count: usize| match halves {
        Halves::Alone => None,
        Halves::Twins(side) => Some(side),
        Halves::Across(side) => match i.cmp(&(count - 1 - i)) {
            std::cmp::Ordering::Less => Some(side),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(side.other()),
        },
    };
    let list = |kind: &str, count: usize| -> Vec<String> {
        let mut stems = (1..)
            .map(|i| format!("{kind}{i}"))
            .filter(|name| is_free(name));
        let mut names: Vec<String> = Vec::new();
        for i in 0..count {
            let name = match (halves, side(i, count)) {
                (Halves::Across(from), Some(side)) if side != from => {
                    twin_name(&names[count - 1 - i]).unwrap_or_default()
                }
                (_, side) => {
                    let stem = stems.next().expect("there is always a higher number");
                    stem + side.map_or("", Side::ending)
                }
            };
            names.push(name);
        }
        names
    };
    let first = |own: Vec<String>, old: &[String]| {
        // Only as long as they still say what goes with what.
        if own.len() == old.len() {
            old.to_vec()
        } else {
            own
        }
    };
    let count = plan.shape.rays;
    let webs = if plan.skin().is_some() { count - 1 } else { 0 };
    let own = FanNames {
        rays: first(list("ray", count), &old[0].rays),
        webs: first(list("skin", webs), &old[0].webs),
        heads: first(
            list("head", plan.heads().map_or(0, |_| count)),
            &old[0].heads,
        ),
    };
    let twin = |names: &[String]| names.iter().filter_map(|name| twin_name(name)).collect();
    let twins = match halves {
        Halves::Twins(_) => FanNames {
            rays: twin(&own.rays),
            webs: twin(&own.webs),
            heads: twin(&own.heads),
        },
        _ => FanNames::default(),
    };
    [own, twins]
}

fn add(body: &mut Body, fan: &Fan, names: &FanNames) -> Option<()> {
    let armature = &mut body.armature;
    for (ray, name) in fan.rays.iter().zip(&names.rays) {
        let toward = match &ray.toward {
            Some((next, t)) => Some((armature.find(next)?, *t)),
            None => None,
        };
        let mut from = armature.find(&ray.from)?;
        for (i, (at, radius)) in ray.points.iter().enumerate() {
            let joint = Joint::new(*at, *radius, fan.softness);
            let name = format!("{name}.{i}");
            from = match i {
                0 => armature.sprout(from, toward, name, joint),
                _ => armature.grow(from, name, joint, Bone::default()),
            };
            body.points.push(from);
        }
    }
    for ((name, ray), limb) in names.heads.iter().zip(&fan.rays).zip(&names.rays) {
        let home = format!("{limb}.{}", ray.points.len() - 1);
        let up = fan.heads?;
        armature.add_head(Head {
            up,
            ..Head::plain(name.as_str(), home)
        });
    }
    let Some(skin) = fan.skin else {
        return Some(());
    };
    let side = |ray: usize| {
        let end = skin.reach * (fan.rays[ray].points.len() - 1) as f32;
        let spot = |joint: f32, along: f32| Hook {
            home: format!("{}.{joint}", names.rays[ray]).into(),
            along,
        };
        let last = end.ceil().max(1.0);
        [spot(0.0, 1.0), spot(last, end - last + 1.0)]
    };
    for (i, name) in names.webs.iter().enumerate() {
        armature.add_web(Web {
            name: name.as_str().into(),
            sides: [side(i), side(i + 1)],
            thickness: skin.thickness,
            hollow: skin.hollow,
        });
    }
    Some(())
}

/// Puts a fan and its twin in the creature's file.
fn write(
    document: &mut Document,
    fans: &[Fan],
    halves: Halves,
    old: &[FanNames; 2],
) -> Option<(Body, [FanNames; 2])> {
    let side = match halves {
        Halves::Alone => FanSide::Alone,
        Halves::Twins(side) => FanSide::On(side),
        Halves::Across(side) => FanSide::Across(side),
    };
    let names = document.add_fan(&fans[0], side, &old[0])?;
    let twins = match fans.get(1) {
        Some(twin) => {
            let side = FanSide::TwinOf(&names);
            document.also(|document| document.add_fan(twin, side, &old[1]))?
        }
        None => FanNames::default(),
    };
    let built = document.build();
    let body = Body {
        points: own_points(&built),
        armature: built.armature?,
    };
    Some((body, [names, twins]))
}

impl Made {
    /// One side of it, as if there were no other.
    fn alone(&self, body: &Armature, is_twin: bool) -> Option<Self> {
        let mut plan = self.plan.clone();
        let mut names = self.names.clone();
        match self.halves {
            Halves::Alone => {}
            Halves::Twins(_) if is_twin => {
                let seat = &mut plan.seat;
                seat.from = body.twin(&seat.from)?;
                if let Some((next, _)) = &mut seat.toward {
                    *next = body.twin(next)?;
                }
                let middle = Vec3::X * body.middle();
                seat.center = mirrored(seat.center - middle) + middle;
                seat.out = mirrored(seat.out);
                // The rays keep their order, and so turn the other way.
                seat.axis = -mirrored(seat.axis);
                for nudge in &mut plan.nudges {
                    nudge.turn = mirrored_turn(nudge.turn);
                }
                names = self.twins.clone();
            }
            Halves::Twins(_) => {}
            Halves::Across(_) => {
                let rays = plan.shape.rays;
                plan.nudges = (0..rays).map(|i| plan.nudge(i, true)).collect();
                plan.shape.slant = 0.0;
            }
        }
        Some(Self {
            plan,
            halves: Halves::Alone,
            names,
            twins: FanNames::default(),
        })
    }

    /// Whether a fan is still as it was made, with nothing else on it.
    fn is_as_made(&self, body: &Armature) -> bool {
        let mut bare = body.clone();
        let limbs = || self.names.rays.iter().chain(&self.twins.rays);
        for limb in limbs() {
            let Some(first) = bare.find(&format!("{limb}.1")) else {
                return false;
            };
            if !bare.remove(first) {
                return false;
            }
        }
        let webs = self.names.webs.len() + self.twins.webs.len();
        let joints = self.names.rays.len() + self.twins.rays.len();
        let joints = joints * (self.plan.shape.bones + 1);
        let count = |body: &Armature| body.joints(&Pose::default()).len();
        // Muscles, plates and limbs on it would be lost.
        let heads = self.names.heads.len() + self.twins.heads.len();
        let is_bare = bare.webs().len() + webs == body.webs().len()
            && bare.heads().len() + heads == body.heads().len()
            && bare.plates().len() == body.plates().len()
            && bare.eyes().len() == body.eyes().len()
            && bare.straps().len() == body.straps().len()
            && count(&bare) + joints == count(body);
        let Some(flesh) = bare.compile().ok().filter(|_| is_bare) else {
            return false;
        };
        let bare = Body {
            armature: bare,
            points: Vec::new(),
        };
        let old = [self.names.clone(), self.twins.clone()];
        let made = build(&bare, &flesh, &self.plan, self.halves, &old);
        let Some((made, ..)) = made else {
            return false;
        };
        let made = &made.armature;
        let is_there = limbs().all(|limb| {
            (0..=self.plan.shape.bones).all(|i| {
                let name = format!("{limb}.{i}");
                let [a, b] = [made, body].map(|body| Some(body.joint_at_rest(body.find(&name)?)));
                let (Some(a), Some(b)) = (a, b) else {
                    return false;
                };
                a.position.distance(b.position) < SLACK && (a.radius - b.radius).abs() < SLACK
            })
        });
        let web = |body: &Armature, name: &str| {
            let web = body.webs().iter().find(|web| *web.name == *name)?;
            Some((web.hollow, web.sides.clone().map(|[_, to]| to)))
        };
        let mut skin = self.names.webs.iter().chain(&self.twins.webs);
        let is_near = |a: f32, b: f32| (a - b).abs() < 0.01;
        is_there
            && skin.all(|name| match (web(made, name), web(body, name)) {
                (Some((a, on_a)), Some((b, on_b))) => {
                    let mut ends = on_a.iter().zip(&on_b);
                    let is_same =
                        |(a, b): (&Hook, &Hook)| a.home == b.home && is_near(a.along, b.along);
                    is_near(a, b) && ends.all(is_same)
                }
                _ => false,
            })
    }
}
