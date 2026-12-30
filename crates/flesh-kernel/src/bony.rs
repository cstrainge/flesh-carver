//! Where bone shows through the skin, for the brush that brings it out.
//!
//! Skin that lies right on a bone shows its shape: a knob over a joint, with a hollow
//! around it, and a ridge along the shaft that sinks away to both sides. A plate under the
//! skin, like a kneecap, stands out in the same way. Which side of a limb the bone shows on
//! is up to where the brush is.

use glam::Vec3;

use crate::{Field, Part, clay::fade, wrinkle};

/// How high the knob over a joint is, in radii of the limb there.
const KNOB: f32 = 0.2;
/// How deep the hollows on both sides of it are.
const HOLLOW: f32 = 0.11;
/// How much of a hollow there is before and behind it, where it runs on into the shafts.
const NECK: f32 = 0.2;
/// How high the ridge along a shaft is, and how deep the hollows next to it are.
const RIDGE: f32 = 0.08;
const FLANK: f32 = 0.07;
/// How wide a knob is at most, next to how far it is to the next joint.
const ROOM: f32 = 0.55;
/// Bones under more flesh than this do not show, in radii of the joint.
const BURIED: [f32; 2] = [1.6, 2.4];

/// The bones of a body.
#[derive(Clone, Debug)]
pub(crate) struct Bones {
    joints: Vec<Joint>,
    shafts: Vec<Shaft>,
    caps: Vec<wrinkle::Cap>,
}

#[derive(Clone, Copy, Debug)]
struct Joint {
    at: Vec3,
    radius: f32,
    /// How wide its knob can be with room for the one next to it.
    size: f32,
    /// The way the limb runs there.
    axis: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct Shaft {
    start: Vec3,
    way: Vec3,
    length: f32,
    radii: [f32; 2],
}

/// Something that shows under the brush, seen from outside.
#[derive(Clone, Copy, Debug)]
struct Bump {
    /// The middle of a knob, or the start of a ridge.
    at: Vec3,
    out: Vec3,
    /// Along a ridge.
    way: Vec3,
    /// How long that is. A knob has no length.
    length: f32,
    radii: [f32; 2],
    /// Whether a knob is on a shaft, which is 1, or by itself, which is 0.
    runs: f32,
    /// How much of it shows.
    shown: f32,
}

impl Bones {
    pub fn new(rest: &Field) -> Self {
        // In the middle of a muscle a limb is in two pieces, but its bone runs on.
        let bones = || rest.parts().iter().filter(|part| !part.is_muscle);
        let is_split = |bone: &&Part| {
            let muscle = format!("{}/front/origin", bone.name);
            rest.part(&muscle).is_some_and(|muscle| muscle.is_muscle)
        };
        let is_at = |a: Vec3, b: Vec3, radius: f32| a.distance(b) < 0.05 * radius;
        let bellies: Vec<_> = bones()
            .filter(is_split)
            .filter_map(|bone| {
                let [from, at] = [bone.rest.start(), bone.rest.end()];
                let way = (at - from).try_normalize()?;
                let straight = |part: &&Part| (part.rest.end() - at).normalize_or_zero().dot(way);
                let next = bones()
                    .filter(|part| is_at(part.rest.start(), at, part.rest.radii()[0]))
                    .max_by(|a, b| straight(a).total_cmp(&straight(b)))?;
                Some((bone, next))
            })
            .collect();
        let mut joints = wrinkle::joints(rest);
        joints.retain(|joint| {
            let mut bellies = bellies.iter().map(|(bone, _)| bone.rest.end());
            !bellies.any(|at| is_at(at, joint.at, joint.radius))
        });
        let places: Vec<Vec3> = joints.iter().map(|joint| joint.at).collect();
        let joints = joints.into_iter().map(|joint| {
            // Bones that meet end to end run on in one line, whichever way each was grown.
            let mut axis = Vec3::ZERO;
            for bone in &joint.bones {
                let way = bone.way * bone.radius;
                axis += if axis.dot(way) < 0.0 { -way } else { way };
            }
            let away = places.iter().map(|at| at.distance(joint.at));
            let next = away.filter(|away| *away > 0.05 * joint.radius);
            let next = next.fold(f32::INFINITY, f32::min);
            Joint {
                at: joint.at,
                radius: joint.radius,
                size: joint.radius.min(ROOM * next),
                axis: axis.normalize_or(Vec3::Y),
            }
        });
        let is_second = |part: &&Part| bellies.iter().any(|(_, next)| next.name == part.name);
        let shafts = bones().filter(|part| !is_second(part));
        let shafts = shafts.filter_map(|part| {
            let next = bellies.iter().find(|(bone, _)| bone.name == part.name);
            let last = next.map_or(part, |(_, next)| next);
            let (start, end) = (part.rest.start(), last.rest.end());
            let radii = [part.rest.radii()[0], last.rest.radii()[1]];
            Some(Shaft {
                start,
                way: (end - start).try_normalize()?,
                length: start.distance(end),
                radii: radii.map(|radius| radius.max(1e-6)),
            })
        });
        Self {
            joints: joints.collect(),
            shafts: shafts.collect(),
            caps: wrinkle::caps(rest),
        }
    }

    /// What shows around a place on the skin, as far as the brush reaches. It shows on the
    /// side that the skin faces there, so one stroke across a row of knuckles finds each.
    pub fn under(&self, at: Vec3, out: Vec3, reach: f32) -> Shown {
        let mut bumps = Vec::new();
        // The way out of the limb, and how much of a bone shows through the flesh there.
        let facing = |from: Vec3, axis: Vec3, radius: f32| {
            let out = out.reject_from_normalized(axis).try_normalize()?;
            let deep = from.dot(out) / radius;
            let [least, most] = BURIED;
            let shown = 1.0 - ease((deep - least) / (most - least));
            Some((out, shown)).filter(|(_, shown)| *shown > 0.0)
        };
        for joint in &self.joints {
            let from = at - joint.at;
            let far = reach + WIDE * joint.radius;
            if from.length() > far + joint.radius {
                continue;
            }
            if let Some((out, shown)) = facing(from, joint.axis, joint.radius) {
                bumps.push(Bump {
                    at: joint.at,
                    out,
                    way: joint.axis,
                    length: 0.0,
                    radii: [joint.size; 2],
                    runs: 1.0,
                    shown,
                });
            }
        }
        for shaft in &self.shafts {
            let along = (at - shaft.start).dot(shaft.way).clamp(0.0, shaft.length);
            let from = at - shaft.start - shaft.way * along;
            let radius = shaft.radius(along);
            if from.length() > reach + 2.0 * radius {
                continue;
            }
            if let Some((out, shown)) = facing(from, shaft.way, radius) {
                bumps.push(Bump {
                    at: shaft.start,
                    out,
                    way: shaft.way,
                    length: shaft.length,
                    radii: shaft.radii,
                    runs: 1.0,
                    shown,
                });
            }
        }
        for cap in &self.caps {
            let from = at - cap.at;
            let is_near = from.length() < reach + WIDE * cap.radius;
            if is_near && out.dot(cap.out) > 0.0 {
                bumps.push(Bump {
                    at: cap.at,
                    out: cap.out,
                    way: cap.out.any_orthonormal_vector(),
                    length: 0.0,
                    // The whole plate stands out, and not only its middle.
                    radii: [cap.radius; 2],
                    runs: 0.0,
                    shown: 1.0,
                });
            }
        }
        Shown(bumps)
    }
}

/// How far the hollow around a knob goes, in radii.
const WIDE: f32 = 1.9;

impl Shaft {
    fn radius(&self, along: f32) -> f32 {
        let [a, b] = self.radii;
        a + (b - a) * along / self.length.max(1e-9)
    }
}

/// The bones that show under one dab.
#[derive(Clone, Debug)]
pub(crate) struct Shown(Vec<Bump>);

impl Shown {
    /// How far the skin stands out over the bones. Below 0 in the hollows.
    pub fn height(&self, q: Vec3) -> f32 {
        // Next to each other they share a hollow, which is as deep as that of one alone.
        let mut sums = [0.0; 2];
        for bump in &self.0 {
            for (sum, part) in sums.iter_mut().zip(bump.heights(q)) {
                *sum += part.powi(4);
            }
        }
        let [up, down] = sums.map(|sum: f32| sum.sqrt().sqrt());
        up - down
    }
}

impl Bump {
    /// How far it stands out, and how deep its hollows are.
    fn heights(&self, q: Vec3) -> [f32; 2] {
        let from = q - self.at;
        let up = from.dot(self.out);
        // Most of what gets asked for is out of reach, and this is asked a lot.
        if up <= 0.0 {
            return [0.0; 2];
        }
        let flat = from - self.out * up;
        let [first, last] = self.radii;
        // Not on the far side of the limb.
        let facing = |radius: f32| self.shown * ease(up / (0.5 * radius));
        if self.length == 0.0 {
            let away = flat.length() / first;
            if away >= WIDE {
                return [0.0; 2];
            }
            let knob = KNOB * fade((away / 0.95).min(1.0));
            let along = flat.dot(self.way) / first / away.max(1e-6);
            let beside = 1.0 - (1.0 - NECK) * self.runs * along * along;
            let hollow = HOLLOW * beside * fade((away - 1.05) / (WIDE - 1.05));
            return [knob, hollow].map(|part| first * part * facing(first));
        }
        let along = flat.dot(self.way);
        if along <= 0.2 * first || self.length - along <= 0.2 * last {
            return [0.0; 2];
        }
        let part = (along / self.length).clamp(0.0, 1.0);
        let radius = first + (last - first) * part;
        let side = (flat - self.way * along).length() / radius;
        let ridge = RIDGE * fade((side / 0.5).min(1.0));
        let flank = FLANK * fade((side - 0.85) / 0.65);
        // The knobs at both ends are wider than the shaft.
        let ends = ease(along / first - 0.2) * ease((self.length - along) / last - 0.2);
        [ridge, flank].map(|part| radius * part * ends * facing(radius))
    }
}

/// Goes from 0 to 1 with no corners.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Armature, Bone, Joint as Limb};

    /// An arm along x that is bent at the elbow, which points back.
    fn arm() -> Field {
        let mut arm = Armature::new("shoulder", Limb::new(Vec3::X * -0.3, 0.06, 0.05));
        let shoulder = arm.find("shoulder").unwrap();
        let elbow = Limb::new(Vec3::Z * -0.05, 0.05, 0.05);
        let elbow = arm.grow(shoulder, "elbow", elbow, Bone::default());
        let wrist = Limb::new(Vec3::X * 0.3, 0.04, 0.02);
        arm.grow(elbow, "wrist", wrist, Bone::default());
        arm.compile().unwrap()
    }

    #[test]
    fn a_joint_stands_out_of_a_hollow_where_the_brush_is() {
        let bones = Bones::new(&arm());
        let elbow = Vec3::new(0.0, 0.0, -0.1);
        let shown = bones.under(elbow, -Vec3::Z, 0.1);
        let height = |away: f32| shown.height(elbow + Vec3::Y * away);
        assert!(height(0.0) > 0.008, "{}", height(0.0));
        assert!(height(0.055) < -0.004, "{}", height(0.055));
        assert_eq!(height(0.2), 0.0);
        // The inside of the elbow is left alone.
        assert_eq!(shown.height(Vec3::ZERO), 0.0);
    }

    #[test]
    fn a_ridge_runs_along_the_shaft() {
        let bones = Bones::new(&arm());
        let top = Vec3::new(0.15, 0.045, -0.025);
        let shown = bones.under(top, Vec3::Y, 0.1);
        let [ridge, flank] = [0.0, 0.032].map(|z| shown.height(top + Vec3::Z * z));
        assert!(ridge > 0.003 && flank < -0.002, "{ridge} {flank}");
    }

    #[test]
    fn a_bone_runs_on_through_the_middle_of_its_muscle() {
        let mut arm = Armature::new("shoulder", Limb::new(Vec3::X * -0.3, 0.06, 0.05));
        let shoulder = arm.find("shoulder").unwrap();
        let belly = Limb::new(Vec3::X * 0.15, 0.04, 0.03);
        let belly = arm.grow(shoulder, "belly", belly, Bone::default());
        let elbow = Limb::new(Vec3::X * 0.15, 0.05, 0.03);
        let elbow = arm.grow(belly, "elbow", elbow, Bone::default());
        arm.add_muscle(belly, elbow, 1.0);
        let bones = Bones::new(&arm.compile().unwrap());
        // From the middle of the bone to both sides of the belly it is one even ridge.
        let height = |x: f32| {
            let top = Vec3::new(x, 0.055, 0.0);
            bones.under(top, Vec3::Y, 0.1).height(top)
        };
        let middle = height(-0.15);
        assert!(middle > 0.003, "{middle}");
        for i in -5..=5 {
            let there = height(-0.15 + 0.01 * i as f32);
            assert!((there - middle).abs() < 0.0005, "{there} {middle} at {i}");
        }
        // The shoulder is a joint, and still a knob.
        assert!(height(-0.3) > 1.5 * middle, "{}", height(-0.3));
    }

    #[test]
    fn nothing_jumps() {
        let bones = Bones::new(&arm());
        let at = Vec3::new(0.02, 0.05, -0.06);
        let shown = bones.under(at, Vec3::Y, 0.1);
        for i in 0..4000 {
            let q = |i: i32| at + Vec3::new(i as f32 * 1e-4 - 0.2, 0.003, 0.01);
            let step = shown.height(q(i + 1)) - shown.height(q(i));
            assert!(step.abs() < 2e-4, "{step} at {i}");
        }
    }

    #[test]
    fn a_stroke_across_a_row_finds_every_knuckle() {
        let mut hand = Armature::new("wrist", Limb::new(Vec3::X * -0.2, 0.06, 0.04));
        let wrist = hand.find("wrist").unwrap();
        let place = |i: usize| Vec3::new(0.0, 0.07 * i as f32, 0.0);
        for (i, [knuckle, tip]) in [["a", "b"], ["c", "d"], ["e", "f"]].into_iter().enumerate() {
            let at = hand.grow(
                wrist,
                knuckle,
                Limb::new(place(i), 0.04, 0.04),
                Bone::default(),
            );
            let end = Limb::new(place(i) + Vec3::X * 0.15, 0.03, 0.03);
            hand.grow(at, tip, end, Bone::default());
        }
        let bones = Bones::new(&hand.compile().unwrap());
        // From anywhere along the row.
        for step in 0..=14 {
            let at = Vec3::new(0.0, 0.01 * step as f32, 0.04);
            let shown = bones.under(at, Vec3::Z, 0.15);
            let height = |y: f32| shown.height(Vec3::new(0.0, y, 0.04));
            for i in 0..2 {
                let y = 0.07 * i as f32;
                let [knuckle, gap] = [height(y), height(y + 0.035)];
                assert!(knuckle > gap + 0.004, "{knuckle} {gap} from {at}");
            }
        }
    }
}
