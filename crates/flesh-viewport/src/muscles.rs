//! Pulling muscles out of limbs.

use flesh_kernel::{Armature, Field, JointId, Pose, Scar, Vec3};

use crate::studio::{Body, straps::Slide};
use crate::{Dial, OrbitCamera, Studio};

/// What a limb without one starts from, which is about as thick as it was.
const FLAT: f32 = 0.9;
/// Pushing a muscle in below this takes it off.
pub(crate) const GONE: f32 = 0.7;
pub(crate) const LARGEST: f32 = 3.0;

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
    /// How its thickest place goes along the bone, if that is what the hand moves.
    slides: Option<Sliding>,
}

struct Sliding {
    slide: Slide,
    from: f32,
    now: f32,
}

/// The muscle of a limb, by the end of the bone it is on.
struct Bulge {
    /// The bone in the pose, and the thickest place of the muscle on it.
    bone: [Vec3; 2],
    place: Vec3,
    /// How far along the bone that is at rest.
    along: f32,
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
        let end = self.bone_under(camera.eye(), ray)?;
        let [_, _, facing] = camera.axes();
        let mut flexing = self.flexing_of(end, facing)?;
        flexing.from = flexing.away(camera.eye(), ray)?;
        self.flexing = Some(flexing);
        Some(())
    }

    /// The end of the bone whose flesh a ray hits first.
    fn bone_under(&self, origin: Vec3, ray: Vec3) -> Option<JointId> {
        let hit = self.seen().raycast(origin, ray)?;
        let weights = self.flesh().weights(hit, 0.0);
        let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        self.armature.find(&part.name)
    }

    /// Whether the limb under a ray has a muscle all along a bone.
    pub fn has_muscle_under(&self, origin: Vec3, ray: Vec3) -> bool {
        let armature = &self.armature;
        self.bone_under(origin, ray).is_some_and(|end| {
            let near = [Some(end), armature.parent_of(end)];
            near.into_iter().flatten().any(|j| armature.is_belly(j))
        })
    }

    /// How big the muscle is on the bone that ends at a joint, if one can be there.
    pub fn limb_muscle_dial(&self, handle: usize) -> Option<Dial> {
        let value = match &self.flexing {
            Some(flexing) => flexing.now,
            None => {
                let now = handle;
                let (then, found) = self.muscle_found.get();
                if then == Some(now) {
                    found?
                } else {
                    // The panels ask all the time, and this reads the whole creature.
                    let found = self
                        .flexing_of(self.handles()[handle].joint, Vec3::Z)
                        .map(|flexing| flexing.size);
                    self.muscle_found.set((Some(now), found));
                    found?
                }
            }
        };
        Some(Dial {
            label: "Muscle".to_owned(),
            value,
            range: [0.0, LARGEST],
        })
    }

    /// Turns that dial. Finish with [`release_muscle`](Self::release_muscle).
    pub fn set_limb_muscle(&mut self, handle: usize, size: f32) {
        if self.flexing.is_none() {
            self.flexing = self.flexing_of(self.handles()[handle].joint, Vec3::Z);
        }
        self.set_muscle(size);
    }

    fn flexing_of(&self, end: JointId, facing: Vec3) -> Option<Flexing> {
        let armature = &self.armature;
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
        Some(Flexing {
            on,
            bone: [place(start)?, place(end)?],
            before: self.body(),
            pose: self.pose.clone(),
            flesh: self.flesh().clone(),
            strokes: self.strokes.clone(),
            facing,
            radius: limb,
            size,
            from: 0.0,
            now: size,
            slides: None,
        })
    }

    /// The muscle on the bone that ends at a handle. The demo arm has no file to move it in.
    fn bulge(&self, handle: usize) -> Option<Bulge> {
        self.document.as_ref()?;
        let armature = &self.armature;
        let end = self.handles().get(handle)?.joint;
        let belly = armature.parent_of(end).filter(|j| armature.is_belly(*j))?;
        let start = armature.parent_of(belly)?;
        let [a, b, c] = [start, belly, end].map(|j| armature.joint_at_rest(j).position);
        let joints = armature.joints(&self.pose);
        let place = |joint: JointId| joints.iter().find(|(j, _)| *j == joint).map(|(_, at)| *at);
        let whole = a.distance(c);
        (whole > 0.0).then_some(Bulge {
            bone: [place(start)?, place(end)?],
            place: place(belly)?,
            along: a.distance(b) / whole,
        })
    }

    /// Where the muscle on the bone that ends at a handle is thickest, if it has one.
    pub fn bulge_place(&self, handle: usize) -> Option<Vec3> {
        Some(self.bulge(handle)?.place)
    }

    /// The end of the bone whose own muscle is under a ray.
    pub fn limb_muscle_under(&self, origin: Vec3, ray: Vec3) -> Option<usize> {
        let end = self.bone_under(origin, ray)?;
        let armature = &self.armature;
        let ends = |handle: &usize| {
            let joint = self.handles()[*handle].joint;
            let belly = armature.parent_of(joint).filter(|j| armature.is_belly(*j));
            belly.is_some_and(|belly| joint == end || belly == end)
        };
        (0..self.handles().len()).find(ends)
    }

    /// Takes hold of the thickest place of the muscle on the bone that ends at a handle, to
    /// slide it along that bone. Finish with [`release_muscle`](Self::release_muscle).
    pub fn bulge_press(&mut self, handle: usize, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        self.try_bulge_press(handle, camera, at).is_some()
    }

    fn try_bulge_press(&mut self, handle: usize, camera: &OrbitCamera, at: [f32; 2]) -> Option<()> {
        let Bulge { bone, along, .. } = self.bulge(handle)?;
        let line = [(0.0, bone[0]), (1.0, bone[1])];
        let slide = Slide::new(&line, along, camera, at)?;
        let mut flexing = self.flexing_of(self.handles()[handle].joint, Vec3::Z)?;
        flexing.slides = Some(Sliding {
            slide,
            from: along,
            now: along,
        });
        self.flexing = Some(flexing);
        Some(())
    }

    pub fn is_sliding_bulge(&self) -> bool {
        let flexing = self.flexing.as_ref();
        flexing.is_some_and(|flexing| flexing.slides.is_some())
    }

    /// Goes on with what [`bulge_press`](Self::bulge_press) started.
    pub fn bulge_drag(&mut self, to: [f32; 2]) {
        let Some(mut flexing) = self.flexing.take() else {
            return;
        };
        if let (Some(slides), Place::Point(joint)) = (&mut flexing.slides, &flexing.on) {
            let [low, high] = flesh_creature::BULGE_AT;
            let at = slides.slide.to(to).clamp(low, high);
            if at != slides.now
                && let Some(body) = self.with_bulge_at(joint, at)
            {
                slides.now = at;
                self.wear(&flexing, body, true);
            }
        }
        self.flexing = Some(flexing);
    }

    fn with_bulge_at(&mut self, joint: &str, at: f32) -> Option<Body> {
        let twin = self.other(joint);
        let document = self.document.as_mut()?;
        if !document.set_bulge_at(joint, at) {
            return None;
        }
        if let Some(twin) = twin {
            document.also(|document| document.set_bulge_at(&twin, at));
        }
        Body::of(document.build())
    }

    /// Puts on what a muscle in hand makes of the body. With `moves_bones` the bone is not in
    /// the same pieces as before.
    fn wear(&mut self, flexing: &Flexing, body: Body, moves_bones: bool) {
        self.pose = flexing
            .pose
            .carried(&flexing.before.armature, &body.armature);
        self.set_body(body);
        self.strokes = flexing.strokes.clone();
        if moves_bones {
            let flesh = self.armature.compile_posed(&self.pose);
            let flesh = flesh.expect("a muscle keeps an armature valid");
            self.move_scars(flexing, &flesh);
        }
        self.repose();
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

    /// Lets go of the muscle in hand.
    pub fn release_muscle(&mut self) {
        let Some(flexing) = self.flexing.take() else {
            return;
        };
        let has_slid = flexing.slides.as_ref().is_some_and(|it| it.now != it.from);
        if flexing.now == flexing.size && !has_slid {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            return;
        }
        if let Some(document) = &mut self.document {
            document.release();
        }
        self.remember_bones(flexing.before, flexing.pose, flexing.strokes);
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
            // The bone may be two now, or the two are one again.
            self.wear(&flexing, body, (size > 0.0) != (flexing.size > 0.0));
            flexing.now = size;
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
        // A bulge that slides changes both halves of its bone.
        let belly = |end: &str| {
            let armature = &flexing.before.armature;
            let belly = armature.parent_of(armature.find(end)?)?;
            armature
                .is_belly(belly)
                .then(|| armature.name(belly).to_owned())
        };
        let ends = [Some(end.as_str()), twin.as_deref()];
        let bellies = ends.map(|end| belly(end?));
        let is_end = |bone: &str| {
            ends.contains(&Some(bone)) || bellies.iter().any(|it| it.as_deref() == Some(bone))
        };
        // Sculpting is held at rest, however the limb is bent.
        let rest = [&flexing.before.armature, &self.armature].map(|body| body.compile());
        for scar in self.strokes.iter_mut().flatten() {
            let mut anchors = scar.points().iter().flatten();
            if anchors.all(|anchor| is_there(&anchor.bone) && !is_end(&anchor.bone)) {
                continue;
            }
            if scar.brush().is_some() {
                if let [Ok(old), Ok(new)] = &rest
                    && let Some(moved) = scar.moved_over(old, new).pop()
                {
                    *scar = moved;
                }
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
        Some(Self { armature, points })
    }
}
