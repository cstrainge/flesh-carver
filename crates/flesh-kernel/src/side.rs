//! The two sides of a creature.
//!
//! What is on both sides is two parts, `arm_left` and `arm_right`, that only their
//! names pair up. Left is the creature's own left as it faces +z, where x is above the
//! root's. A part without a side in its
//! name is its own twin if it is in the middle, and has none anywhere else.

use std::{collections::HashMap, sync::Arc};

use glam::{Quat, Vec3};

use crate::{
    Armature, Bend, FeatherRow, JointId, Lesson, Plate, Root, Scar, Strap, Tie, Web,
    bones::limb_of, scar::Anchor, scar::bind_to_plate,
};

/// How far off the middle a joint or a plate can be and still count as there, relative
/// to its size.
const OFF_JOINT: f32 = 0.1;
const OFF_PLATE: f32 = 0.25;
/// The same for a strap, relative to how thick its ends are.
const OFF_STRAP: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// The side of what is this far from the middle along x.
    pub fn at(off: f32) -> Self {
        if off > 0.0 { Self::Left } else { Self::Right }
    }

    /// The side that the name of a part, joint or bone tells.
    pub fn of(name: &str) -> Option<Self> {
        let part = name.split('.').next()?;
        let sides = [Self::Left, Self::Right].into_iter();
        let mut sides = sides.filter(|side| part.len() > side.ending().len());
        sides.find(|side| part.ends_with(side.ending()))
    }

    pub fn ending(self) -> &'static str {
        match self {
            Self::Left => "_left",
            Self::Right => "_right",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// What a part, joint or bone is called on the other side. `None` if its name has no
/// side.
pub fn twin_name(name: &str) -> Option<String> {
    let side = Side::of(name)?;
    let part = name.split('.').next()?;
    let stem = part.strip_suffix(side.ending())?;
    let rest = &name[part.len()..];
    Some(format!("{stem}{}{rest}", side.other().ending()))
}

/// A direction or an offset, as seen in a mirror that stands in the middle.
pub fn mirrored(v: Vec3) -> Vec3 {
    v * Vec3::new(-1.0, 1.0, 1.0)
}

/// An axis to turn about, as seen in that mirror.
fn mirrored_axis(axis: Vec3) -> Vec3 {
    -mirrored(axis)
}

/// A turn, as seen in that mirror.
pub fn mirrored_turn(turn: Quat) -> Quat {
    let axis = mirrored_axis(turn.xyz());
    Quat::from_xyzw(axis.x, axis.y, axis.z, turn.w)
}

impl Armature {
    /// Where the middle is that divides the sides, as an x at rest.
    pub fn middle(&self) -> f32 {
        self.joint_at_rest(Self::ROOT).position.x
    }

    /// Whether a joint and all before it are in the middle.
    pub fn is_in_middle(&self, joint: JointId) -> bool {
        let mut at = Some(joint);
        while let Some(joint) = at {
            let place = self.joint_at_rest(joint);
            let off = (place.position.x - self.middle()).abs();
            if Side::of(self.name(joint)).is_some() || off > OFF_JOINT * place.radius {
                return false;
            }
            at = self.parent_of(joint);
        }
        true
    }

    /// The name of the joint, plate, strap or beat on the other side that belongs with this
    /// one. That is the thing itself if it is in the middle. `None` if there is none.
    pub fn twin(&self, name: &str) -> Option<Arc<str>> {
        if let Some((limb, number)) = name.split_once('/') {
            // A segment of a limb.
            let twin = self.twin(self.name(self.first_of(limb)?))?;
            let twin = limb_of(&twin);
            let is_there = !self.segments(twin).is_empty();
            return is_there.then(|| format!("{twin}/{number}").into());
        }
        let plate = |name: &str| self.plates().iter().find(|plate| *plate.name == *name);
        if let Some(twin) = twin_name(name) {
            let is_there = self.find(&twin).is_some()
                || plate(&twin).is_some()
                || self.straps().iter().any(|strap| *strap.name == *twin)
                || self.webs().iter().any(|web| *web.name == *twin)
                || self.eyes().iter().any(|eye| *eye.name == *twin)
                || self.heads().iter().any(|head| *head.name == *twin);
            return is_there.then(|| twin.into());
        }
        let is_in_middle = match (plate(name), self.find(name)) {
            (Some(plate), _) => self
                .find(&plate.home)
                .is_some_and(|home| self.is_in_middle(home) && plate.is_centered()),
            (None, Some(joint)) => self.is_in_middle(joint),
            (None, None) => self.beats().iter().any(|beat| *beat.name == *name),
        };
        is_in_middle.then(|| name.into())
    }

    /// The same string for the other side. `None` if that is this one, or if nothing on
    /// that side belongs with its ends.
    ///
    /// One that listens to a beat has none either. Its plates' twins go on it instead,
    /// see [`both_sides`](Self::both_sides).
    pub fn twin_tie(&self, tie: &Tie) -> Option<Tie> {
        let from = self.twin(&tie.from)?;
        if self.beats().iter().any(|beat| beat.name == from) {
            return None;
        }
        let twins = tie.to.iter().filter_map(|to| self.twin(to));
        // A plate cannot be tied to the same thing twice.
        let to: Vec<_> = twins
            .filter(|to| from != tie.from || !tie.to.contains(to))
            .collect();
        // The turn of a joint is told as it is. All else is told for the right side.
        let is_joint = self.find(&from).is_some();
        let lesson = tie.lesson.map(|lesson| Lesson {
            when: if is_joint {
                mirrored_axis(lesson.when)
            } else {
                lesson.when
            },
            ..lesson
        });
        (!to.is_empty()).then(|| Tie {
            name: twin_name(&tie.name).map_or_else(|| tie.name.clone(), Into::into),
            from,
            to,
            lesson,
            ..tie.clone()
        })
    }

    /// Plates, with those of their twins that are not among them at the end.
    pub fn both_sides(&self, plates: &[Arc<str>]) -> Vec<Arc<str>> {
        let twins = plates.iter().filter_map(|plate| self.twin(plate));
        let twins = twins.filter(|twin| !plates.contains(twin));
        plates.iter().cloned().chain(twins).collect()
    }
}

impl Plate {
    /// Whether it is as much on one side of its bone as on the other.
    fn is_centered(&self) -> bool {
        let sides = self.outline.iter().map(|corner| corner.x);
        let [low, high] = sides.fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], x| {
            [low.min(x), high.max(x)]
        });
        // Something thin right on the line has no width to speak of.
        let size = (high - low).max(self.thickness);
        (low + high).abs() * 0.5 <= OFF_PLATE * size
    }

    /// The same plate on the other side of `body`. `None` if it is in the middle, or if
    /// the bone that it is on has no twin. Name it before use.
    pub fn twin(&self, body: &Armature) -> Option<Self> {
        let home = body.twin(&self.home)?;
        if home == self.home && self.is_centered() {
            return None;
        }
        Some(Self {
            home,
            outline: self
                .outline
                .iter()
                .map(|corner| mirrored(*corner))
                .collect(),
            lift: mirrored(self.lift),
            ..self.clone()
        })
    }
}

impl Root {
    /// The same place on the other side of `body`. `None` if its bone has no twin.
    pub fn twin(&self, body: &Armature) -> Option<Self> {
        Some(Self {
            home: body.twin(&self.home)?,
            offset: mirrored(self.offset),
            ..self.clone()
        })
    }
}

impl Strap {
    /// The same strap on the other side of `body`. `None` if it runs along the middle or
    /// straight across it, or if a bone that it is on has no twin. Name it before use.
    pub fn twin(&self, body: &Armature) -> Option<Self> {
        let [from, to] = &self.ends;
        let ends = [from.twin(body)?, to.twin(body)?];
        let is_same = |a: &Root, b: &Root| {
            let off = OFF_STRAP * self.thickness;
            a.home == b.home && a.along == b.along && a.offset.distance(b.offset) < off
        };
        let is_along = is_same(&ends[0], from) && is_same(&ends[1], to);
        let is_across = {
            // The hand never puts both ends down exactly as far along.
            let level = |root: &Root| Root {
                along: 0.0,
                ..root.clone()
            };
            let near = (ends[0].along - to.along).abs() < 0.1;
            near && is_same(&level(&ends[0]), &level(to))
        };
        let group = self.group.as_ref();
        let twin_of = |group: &Arc<str>| twin_name(group).map_or_else(|| group.clone(), Into::into);
        (!(is_along && self.around == 0.0) && !is_across).then(|| Self {
            ends,
            group: group.map(twin_of),
            bends: self.mirrored_bends(),
            around: -self.around,
            ..self.clone()
        })
    }

    /// Its bends, as seen in the mirror.
    pub fn mirrored_bends(&self) -> Vec<Bend> {
        let mirrored = self.bends.iter().map(|bend| Bend {
            aside: -bend.aside,
            ..*bend
        });
        mirrored.collect()
    }

    /// The side of the body that most of it is on, by its bones or, in the middle, by
    /// which way it is from them.
    pub fn side(&self, body: &Armature) -> Side {
        let named = self.ends.iter().find_map(|end| Side::of(&end.home));
        named.unwrap_or_else(|| {
            let flesh = body.compile().ok();
            let aside = self.ends.iter().map(|end| {
                let part = flesh.as_ref().and_then(|flesh| flesh.part(&end.home));
                part.map_or(0.0, |part| {
                    let [side, _, front] = part.rest.frame();
                    (side * end.offset.x + front * end.offset.z).x
                })
            });
            Side::at(aside.sum())
        })
    }
}

impl Web {
    /// The same skin on the other side of `body`. `None` if that is this one, or if a bone
    /// that it hangs on has no twin. Name it before use.
    pub fn twin(&self, body: &Armature) -> Option<Self> {
        let side = |side: &Vec<Root>| {
            let side = side.iter().map(|spot| spot.twin(body));
            side.collect::<Option<Vec<_>>>()
        };
        let [a, b] = &self.sides;
        let sides = [side(a)?, side(b)?];
        // A hand never draws it exactly in the middle.
        let is_near = |a: &[Root], b: &[Root]| {
            let mut spots = a.iter().zip(b);
            a.len() == b.len()
                && spots.all(|(a, b)| {
                    a.home == b.home
                        && a.along == b.along
                        && a.offset.distance(b.offset) <= self.thickness
                })
        };
        let is_same = (is_near(&sides[0], a) && is_near(&sides[1], b))
            || (is_near(&sides[1], a) && is_near(&sides[0], b));
        (!is_same).then(|| Self {
            sides,
            ..self.clone()
        })
    }
}

impl Scar {
    /// The same scar on the other side of `body`. Points on parts that have no twin are
    /// left out. `None` if that leaves nothing to see.
    pub fn twin(&self, body: &Armature) -> Option<Self> {
        self.on_other_side(body).map(Self::turned_over)
    }

    fn on_other_side(&self, body: &Armature) -> Option<Self> {
        // A plate across the middle is its own twin, but need not lie straight.
        let holder = self.points().first().and_then(|anchors| anchors.first());
        let across = holder.map(|anchor| &anchor.bone).filter(|name| {
            let is_plate = body.plates().iter().any(|plate| plate.name == **name);
            is_plate && body.twin(name).as_ref() == Some(name)
        });
        if let Some(name) = across {
            let flesh = body.compile().ok()?;
            let plate = flesh.plate(name)?;
            let points = self.points().iter().flatten().map(|anchor| {
                let there = plate.outside(plate.held(anchor.coords));
                vec![bind_to_plate(plate, mirrored(there))]
            });
            let twin = self.with_points(points.collect());
            let hair = self.mirrored_hair(Some([plate.turn; 2]));
            return Some(hair.map_or(twin.clone(), |hair| twin.with_hair(hair)));
        }
        let on_plates = self.hair().and(holder).and_then(|anchor| {
            // Both have to be known, and only a creature at rest is even.
            let flesh = body.compile().ok()?;
            let from = flesh.plate(&anchor.bone)?.turn;
            Some([from, flesh.plate(&body.twin(&anchor.bone)?)?.turn])
        });
        // All are on a few bones, and to look for one takes a while.
        let mut bones: HashMap<&Arc<str>, Option<Arc<str>>> = HashMap::new();
        let points = self.points().iter().map(|anchors| {
            let twins = anchors.iter().filter_map(|anchor| {
                let bone = bones.entry(&anchor.bone);
                let mut twin = Anchor {
                    bone: bone.or_insert_with(|| body.twin(&anchor.bone)).clone()?,
                    ..anchor.clone()
                };
                twin.coords.direction = mirrored(twin.coords.direction);
                Some(twin)
            });
            let twins: Vec<_> = twins.collect();
            let weight: f32 = twins.iter().map(|anchor| anchor.weight).sum();
            (weight > 0.5).then_some(twins)
        });
        let mut twin = self.with_each_point(points);
        if let Some(hair) = self.mirrored_hair(on_plates) {
            twin = twin.with_hair(hair);
        }
        if let Some(row) = twin.row().map(FeatherRow::mirrored) {
            twin = twin.with_row(row);
        }
        twin.is_visible().then_some(twin)
    }
}
