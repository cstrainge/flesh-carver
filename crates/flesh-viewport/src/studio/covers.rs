//! One skin over the last bone of a limb, so that it can take any shape and have a mouth.

use std::{f32::consts::PI, sync::Arc};

use flesh_creature::Called;
use flesh_kernel::{Armature, Head, HeadMap, Mouth, Part, Side, Vec3, twin_name};

use super::Studio;
use crate::shape::reach;

/// How broadly the limb melts into its skin, relative to the length of that.
const SOFTNESS: f32 = 0.03;
/// How far behind the bone the skin starts, relative to how thick the limb is there.
const BEHIND: f32 = 0.5;
/// How far down in the head a new mouth hangs, relative to how thick it is there.
const HINGE: f32 = 0.2;

impl Studio {
    /// Gives the end of the limb that is under a point of the surface a skin of its own, in
    /// the shape that it has. Returns the name of that. `None` if this is not the end of a
    /// limb, or if the creature's file keeps it as it is.
    ///
    /// It counts as a change to the shape of the body, like a drag that is not over yet.
    pub(crate) fn cover(&mut self, hit: Vec3, mouth: Option<Mouth>) -> Option<Arc<str>> {
        let weights = self.flesh().weights(hit, 0.0);
        let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let joint = self.armature.find(&part.name)?;
        let is_covered = |home: &str| self.armature.heads().iter().any(|h| *h.home == *home);
        let joints = self.armature.joints(&self.pose);
        let is_end = |(other, _): &(_, Vec3)| self.armature.parent_of(*other) != Some(joint);
        if part.is_muscle || !joints.iter().all(is_end) || is_covered(&part.name) {
            return None;
        }
        let head = wrapped(part, mouth)?;
        let twin = twin_name(&head.home).filter(|_| self.mirror);
        let twin = twin.filter(|home| self.armature.find(home).is_some() && !is_covered(home));
        let twin = twin.map(|home| Head {
            home: home.into(),
            up: head.up * Vec3::new(-1.0, 1.0, 1.0),
            ..head.clone()
        });
        self.hold_all();
        let Some(document) = &mut self.document else {
            let is_free = |armature: &Armature, name: &str| {
                armature.heads().iter().all(|head| *head.name != *name)
            };
            let mut name = None;
            for head in [Some(head), twin].into_iter().flatten() {
                let mut names = (1..).map(|i| format!("head{i}"));
                let free = names.find(|name| is_free(&self.armature, name))?;
                let free: Arc<str> = free.into();
                name.get_or_insert(free.clone());
                self.armature.add_head(Head { name: free, ..head });
            }
            self.reshaped();
            return name;
        };
        let called = match Side::of(&head.home).filter(|_| twin.is_some()) {
            Some(side) => Called::On(side),
            None => Called::Alone,
        };
        let name = document.add_head(&head, called)?;
        if let Some(twin) = twin {
            document.also(|document| document.add_head(&twin, Called::TwinOf(&name)));
        }
        self.armature = document.build().armature?;
        self.reshaped();
        Some(name.into())
    }
}

/// A skin just around the flesh of a bone.
fn wrapped(part: &Part, mouth: Option<Mouth>) -> Option<Head> {
    let bone = &part.rest;
    let [start, end] = bone.radii();
    let (behind, ahead) = (BEHIND * start, end);
    let length = behind + bone.length() + ahead;
    let [behind, ahead] = [behind, ahead].map(|over| over / length);
    if bone.length() <= 0.0 || behind.max(ahead) > 0.45 {
        return None;
    }
    let [_, axis, _] = bone.frame();
    let up = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
    let top = up.reject_from_normalized(axis).normalize();
    let side = top.cross(axis);
    let radius = |along: f32, around: f32| {
        // Beyond the ends it is as thick as there, and the ends round it off.
        let t = ((along - behind) / (1.0 - behind - ahead)).clamp(0.0, 1.0);
        let (sin, cos) = (around * PI).sin_cos();
        let on = bone.start().lerp(bone.end(), t);
        // The bone under it melts into it, which makes that a little thicker.
        reach(bone, on, top * cos + side * sin) / length - 0.25 * SOFTNESS
    };
    let ends = [behind.max(0.02), ahead.max(0.02)];
    let map = HeadMap::around(|along, around| radius(along, around).max(0.004), ends)?;
    let mouth = mouth.map(|mouth| {
        let mut hinge = mouth.hinge;
        hinge.y = -HINGE * map.radius(hinge.x, 1.0);
        Mouth { hinge, ..mouth }.limited()
    });
    Some(Head {
        name: "head".into(),
        home: part.name.clone(),
        map,
        overhang: [behind, ahead],
        up,
        softness: SOFTNESS,
        mouth,
    })
}
