//! Pulling muscles out of limbs.

use flesh_creature::SaveError;
use flesh_kernel::{Armature, Field, JointId, Pose, Scar, Vec3};

use crate::{OrbitCamera, Studio, studio::Body};

/// The size of a muscle that only gets a click, relative to its limb.
const MIDDLING: f32 = 1.25;
/// What a limb without one starts from, which is about as thick as it was.
const FLAT: f32 = 0.9;
/// Pushing a muscle in below this takes it off.
const GONE: f32 = 0.7;
const LARGEST: f32 = 3.0;

/// A muscle in the hand.
pub(crate) struct Flexing {
    on: Place,
    /// Everything as it was. Each pull starts over from here.
    before: Body,
    pose: Pose,
    flesh: Field,
    strokes: Vec<Vec<Scar>>,
    /// The bone it lies on, and the way the camera faced.
    bone: [Vec3; 2],
    facing: Vec3,
    /// How thick the limb is without it.
    radius: f32,
    /// How big it was, and how far from the bone the pointer took hold.
    size: f32,
    from: f32,
    /// How big it is now.
    now: f32,
}

#[derive(Clone)]
enum Place {
    /// On the bone that ends at a point of the creature's file.
    Point(String),
    /// In the demo arm, which has no file: a joint that is a belly already.
    Belly(JointId, f32),
}

impl Studio {
    /// Takes hold of the limb under a ray, to put a muscle on it. Returns false if
    /// there is none, or none that can have one.
    pub fn press_muscle(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        self.try_press_muscle(camera, ray).is_some()
    }

    fn try_press_muscle(&mut self, camera: &OrbitCamera, ray: Vec3) -> Option<()> {
        let hit = self.flesh.raycast(camera.eye(), ray)?;
        let weights = self.flesh.weights(hit, 0.0);
        let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let armature = &self.armature;
        let end = armature.find(&part.name)?;
        // A belly divides its bone in two.
        let belly = [Some(end), armature.parent_of(end)];
        let belly = belly.into_iter().flatten().find(|j| armature.is_belly(*j));
        let joints = armature.joints(&self.pose);
        let end = match belly {
            Some(belly) if belly == end => {
                joints.iter().map(|(joint, _)| *joint).find(|joint| {
                    armature.parent_of(*joint) == Some(belly) && !armature.is_sprout(*joint)
                })?
            }
            _ => end,
        };
        let start = armature.parent_of(belly.unwrap_or(end))?;
        let radius = |joint: JointId| armature.joint_at_rest(joint).radius;
        let limb = 0.5 * (radius(start) + radius(end));
        let (on, size) = match &self.document {
            Some(document) => {
                let name = armature.name(end);
                (Place::Point(name.to_owned()), document.muscle(name)?)
            }
            None => (Place::Belly(belly?, radius(belly?)), radius(belly?) / limb),
        };
        let place = |joint: JointId| joints.iter().find(|(j, _)| *j == joint).map(|(_, at)| *at);
        let [_, _, facing] = camera.axes();
        let mut flexing = Flexing {
            on,
            bone: [place(start)?, place(end)?],
            before: self.body(),
            pose: self.pose.clone(),
            flesh: self.flesh.clone(),
            strokes: self.strokes.clone(),
            facing,
            radius: limb,
            size,
            from: 0.0,
            now: size,
        };
        flexing.from = flexing.away(camera.eye(), ray)?;
        self.flexing = Some(flexing);
        Some(())
    }

    /// The handle at the far end of the limb that the muscle in hand is on.
    pub fn muscle_end(&self) -> Option<usize> {
        match &self.flexing.as_ref()?.on {
            Place::Point(joint) => self.handle_named(joint),
            Place::Belly(belly, _) => {
                let mut after = self.handles().iter().enumerate();
                after.find_map(|(handle, _)| {
                    let joint = self.armature.find(self.handle_name(handle))?;
                    (self.armature.parent_of(joint) == Some(*belly)).then_some(handle)
                })
            }
        }
    }

    /// Makes the muscle in hand as big as the pointer pulls it.
    pub fn pull_muscle(&mut self, origin: Vec3, ray: Vec3) {
        let Some(flexing) = &self.flexing else {
            return;
        };
        let Some(away) = flexing.away(origin, ray) else {
            return;
        };
        // A click that shakes a little is still a click.
        let has_moved = flexing.now != flexing.size;
        if !has_moved && (away - flexing.from).abs() < 0.05 * flexing.radius {
            return;
        }
        let start = if flexing.size > 0.0 {
            flexing.size
        } else {
            FLAT
        };
        let size = start + (away - flexing.from) / flexing.radius;
        self.set_muscle(size);
    }

    /// Lets go of the muscle in hand, and saves the creature if it has a file.
    pub fn release_muscle(&mut self) -> Result<(), SaveError> {
        let is_click = self.flexing.as_ref().is_some_and(|f| f.now == f.size);
        if is_click && self.flexing.as_ref().is_some_and(|f| f.size == 0.0) {
            self.set_muscle(MIDDLING);
        }
        let Some(flexing) = self.flexing.take() else {
            return Ok(());
        };
        if flexing.now == flexing.size {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            return Ok(());
        }
        let saved = match &mut self.document {
            Some(document) => document.release(),
            None => Ok(()),
        };
        self.remember_bones(flexing.before, flexing.pose, flexing.strokes);
        saved.and(self.save_carving())
    }

    fn set_muscle(&mut self, size: f32) {
        let Some(mut flexing) = self.flexing.take() else {
            return;
        };
        let size = match &flexing.on {
            Place::Point(_) if size < GONE => 0.0,
            _ => (size.clamp(GONE, LARGEST) * 100.0).round() / 100.0,
        };
        if let Some(body) = self.with_muscle(&flexing, size) {
            self.pose = flexing
                .pose
                .carried(&flexing.before.armature, &body.armature);
            self.set_body(body);
            self.strokes = flexing.strokes.clone();
            if (size > 0.0) != (flexing.size > 0.0) {
                // The bone is now two, or the two are one again.
                let flesh = self.armature.compile_posed(&self.pose);
                let flesh = flesh.expect("a muscle keeps an armature valid");
                self.move_scars(&flexing, &flesh);
            }
            flexing.now = size;
            self.repose();
        }
        self.flexing = Some(flexing);
    }

    fn with_muscle(&mut self, flexing: &Flexing, size: f32) -> Option<Body> {
        match &flexing.on {
            Place::Point(joint) => {
                let twin = self.other(joint);
                let document = self.document.as_mut()?;
                if !document.set_muscle(joint, size) {
                    return None;
                }
                if let Some(twin) = twin {
                    document.also(|document| document.set_muscle(&twin, size));
                }
                Body::of(document.build())
            }
            Place::Belly(belly, radius) => {
                let mut body = flexing.before.clone();
                let radius = radius * size / flexing.size;
                body.armature.set_radius(*belly, radius);
                Some(body)
            }
        }
    }

    /// Lays the scars on bones that are gone onto the new flesh, where they were.
    fn move_scars(&mut self, flexing: &Flexing, flesh: &Field) {
        // Plates keep what is on them.
        let is_there =
            |bone: &str| self.armature.find(bone).is_some() || flesh.plate(bone).is_some();
        // The joint at the end keeps its name when the bone to it gets shorter.
        let end = match &flexing.on {
            Place::Point(joint) => joint,
            Place::Belly(..) => return,
        };
        let twin = self.other(end);
        let is_end = |bone: &str| bone == end || twin.as_deref() == Some(bone);
        for scar in self.strokes.iter_mut().flatten() {
            let mut anchors = scar.points().iter().flatten();
            if anchors.all(|anchor| is_there(&anchor.bone) && !is_end(&anchor.bone)) {
                continue;
            }
            let strand = scar.strand(&flexing.flesh);
            let mut moved = Scar::new(scar.width());
            for point in strand.points() {
                moved.push(flesh, point.position);
            }
            *scar = moved;
        }
    }
}

impl Flexing {
    /// How far from the bone a ray passes, in the plane that faces the camera.
    fn away(&self, origin: Vec3, ray: Vec3) -> Option<f32> {
        away_from(self.bone, self.facing, origin, ray)
    }
}

/// How far from a bone a ray passes, in the plane through it that faces the camera.
pub(crate) fn away_from(
    [start, end]: [Vec3; 2],
    facing: Vec3,
    origin: Vec3,
    ray: Vec3,
) -> Option<f32> {
    let t = (start.midpoint(end) - origin).dot(facing) / ray.dot(facing);
    let across = (end - start).reject_from(facing).try_normalize();
    let at = origin + ray * t - start.midpoint(end);
    let away = across.map_or(at, |across| at.reject_from(across)).length();
    (away.is_finite() && t > 0.0).then_some(away)
}

impl Body {
    fn of(built: flesh_creature::Body) -> Option<Self> {
        let points = crate::studio::own_points(&built);
        let armature: Armature = built.armature?;
        Some(Self {
            armature,
            points,
            joints: Default::default(),
        })
    }
}
