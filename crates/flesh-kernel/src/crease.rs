//! Lines in the skin where a joint bends it.
//!
//! They are cut into the [`Clay`](crate::Clay) on the body at rest before anything that an
//! artist sculpts, so they follow the skin through every pose and take no time to draw.

use std::{
    f32::consts::{FRAC_PI_2, PI},
    sync::Arc,
};

use glam::Vec3;

use crate::{Armature, Field, JointId, Pose, scar::bind};

/// A joint that is straighter than this at rest does not tell which way it bends.
const STRAIGHT: f32 = 0.1;
/// How far out the skin can be, next to how thick the joint is.
const FAR: f32 = 4.0;
/// The least say that the bones of a joint have in the skin that it creases.
const OWN: f32 = 0.3;
/// How far apart the points of a line are, in its widths.
const SPACING: f32 = 0.25;
/// How strong the strongest lines are.
const STRENGTH: f32 = 0.8;
/// Lines fade out over this much of their way to either end.
const FADE: f32 = 0.5;
/// How deep a line is, how sharp, and how high the skin next to it stands, in widths.
const CUT: f32 = 0.35;
const SHARP: f32 = 4.5;
const LIP: f32 = 0.06;

/// The creases at one joint, at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct Crease {
    /// The bones that meet there.
    bones: Vec<Arc<str>>,
    at: Vec3,
    /// The way of the bone that leads there, and of what is beyond.
    ways: [Vec3; 2],
    radius: f32,
    depth: f32,
    /// The side that closes when the joint bends, if it is known.
    inside: Option<Vec3>,
}

impl Crease {
    /// Whether all bones that meet there are among those.
    pub(crate) fn is_on(&self, bones: impl Fn(&str) -> bool) -> bool {
        self.bones.iter().all(|bone| bones(bone))
    }

    /// How thick the limb is there. No line is as wide.
    pub(crate) fn radius(&self) -> f32 {
        self.radius
    }
}

/// Where a line goes. Lengths are in the thickness of the joint.
struct Course {
    /// Its middle: which way that is from the joint, and how far along the limb.
    toward: Vec3,
    along: f32,
    /// How far it goes around to either side.
    turn: f32,
    /// How much closer to the joint its ends are than its middle, from 0 to 1.
    bow: f32,
    width: f32,
    strength: f32,
}

/// One line in the skin.
pub(crate) struct Line {
    /// How far to either side it does something.
    pub width: f32,
    /// Places on the skin, the way out of it there, and how deep the line is.
    points: Vec<(Vec3, Vec3, f32)>,
}

impl Armature {
    /// The creases of all joints that have any. `thick` is this armature with its fat on.
    pub(crate) fn creases(&self, thick: &Self) -> Vec<Crease> {
        let joints = self.joints(&Pose::default()).into_iter();
        let creased = joints.filter_map(|(id, _)| {
            let joint = self.joint_at_rest(id);
            if joint.crease <= 0.0 || !self.folds(id) {
                return None;
            }
            let parent = self.joint_at_rest(self.parent_of(id)?);
            let before = (joint.position - parent.position).try_normalize()?;
            let [beyond, _] = self.limb_beyond(id);
            let inside = match self.hinge(id) {
                // It closes further than it opens, or the other way around.
                Some(hinge) => {
                    let way = hinge.axis.cross(beyond);
                    let [open, closed] = hinge.range;
                    Some(if closed >= -open { way } else { -way })
                }
                None => (before.angle_between(beyond) > STRAIGHT).then_some(beyond - before),
            };
            let ends = self.ends_beyond(id.0).map(|end| self.name(JointId(end)));
            let bones = std::iter::once(self.name(id)).chain(ends);
            Some(Crease {
                bones: bones.map(Arc::from).collect(),
                at: joint.position,
                ways: [before, beyond],
                radius: thick.joint_at_rest(id).radius,
                depth: joint.crease,
                inside,
            })
        });
        creased.collect()
    }
}

impl Crease {
    /// Whether another one would look the same.
    pub(crate) fn is_like(&self, other: &Self) -> bool {
        let near = |a: Vec3, b: Vec3, most: f32| a.distance(b) < most;
        let same_side = match (self.inside, other.inside) {
            (Some(a), Some(b)) => near(a.normalize_or_zero(), b.normalize_or_zero(), 0.05),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_side
            && self.bones == other.bones
            && (self.depth - other.depth).abs() < 1e-3
            && (self.radius - other.radius).abs() < 0.02 * self.radius
            && near(self.at, other.at, 0.05 * self.radius)
            && (0..2).all(|i| near(self.ways[i], other.ways[i], 0.05))
    }

    /// The lines in the skin of a body at rest.
    pub(crate) fn lines(&self, rest: &Field) -> Vec<Line> {
        let [before, beyond] = self.ways;
        let axis = (before + beyond).try_normalize().unwrap_or(beyond);
        let square = |way: Vec3| way.reject_from_normalized(axis).try_normalize();
        let courses = match self.inside.and_then(square) {
            Some(inside) => Self::bending(inside),
            None => Self::all_around(axis.any_orthonormal_vector(), axis),
        };
        let lines = courses
            .iter()
            .flat_map(|course| self.lay(course, axis, rest));
        lines.collect()
    }

    /// Short lines on the outside that crowd like on a knuckle, where the skin has some to
    /// spare for when the joint closes, and on the inside long ones that come around the
    /// sides, where it folds.
    fn bending(inside: Vec3) -> Vec<Course> {
        let outer = [
            (0.0, 1.25, 0.0, 1.0),
            (0.27, 1.15, 0.35, 0.8),
            (-0.27, 1.15, 0.35, 0.8),
            (0.56, 0.9, 0.5, 0.5),
            (-0.56, 0.9, 0.5, 0.5),
        ];
        let outer = outer.map(|(along, turn, bow, strength)| Course {
            toward: -inside,
            along,
            turn,
            bow,
            width: 0.3,
            strength,
        });
        let inner = [(-0.13, 1.95, 1.0), (0.17, 1.6, 0.7)];
        let inner = inner.map(|(along, turn, strength)| Course {
            toward: inside,
            along,
            turn,
            bow: 0.6,
            width: 0.62,
            strength,
        });
        outer.into_iter().chain(inner).collect()
    }

    /// Rings, for a joint that bends any way.
    fn all_around(front: Vec3, axis: Vec3) -> Vec<Course> {
        let sides = [front, axis.cross(front), -front, front.cross(axis)];
        let rings = [(0.0, 1.0), (0.36, 0.6), (-0.36, 0.6)];
        let lines = sides.into_iter().flat_map(|toward| {
            rings.map(|(along, strength)| Course {
                toward,
                along,
                turn: FRAC_PI_2 * (1.0 + FADE),
                bow: 0.0,
                width: 0.36,
                strength,
            })
        });
        lines.collect()
    }

    /// Lays a line on the skin. It comes in pieces if there is something in its way.
    fn lay(&self, course: &Course, axis: Vec3, rest: &Field) -> Vec<Line> {
        let width = course.width * self.radius;
        let side = axis.cross(course.toward);
        let count = (course.turn * self.radius / (SPACING * width)).ceil() as i32;
        let mut lines: Vec<Line> = Vec::new();
        let mut last: Option<Vec3> = None;
        for i in -count..=count {
            let t = i as f32 / count as f32;
            let turn = t * course.turn;
            let toward = course.toward * turn.cos() + side * turn.sin();
            // Skin does not fold along a ruler. Both sides of a body fold alike.
            let uneven = 0.03 * (3.3 * turn).cos() * (9.0 * course.along).cos();
            let along = course.along * (1.0 - course.bow * t * t) + uneven;
            let here = self.skin(rest, along * self.radius, toward);
            let Some(p) = here else {
                continue;
            };
            // It bridges small gaps, but does not go across to another finger.
            if last.is_none_or(|last| p.distance(last) > width) {
                lines.push(Line {
                    width,
                    points: Vec::new(),
                });
            }
            last = here;
            let fade = ((1.0 - t.abs()) / FADE).clamp(0.0, 1.0);
            let fade = 0.5 - 0.5 * (PI * fade).cos();
            let strength = STRENGTH * self.depth * course.strength * fade;
            let h = 0.4 * width;
            let slope =
                [Vec3::X, Vec3::Y, Vec3::Z].map(|e| rest.body(p + e * h) - rest.body(p - e * h));
            let out = Vec3::from_array(slope).normalize_or(toward);
            let line = lines.last_mut().expect("one was just begun");
            line.points.push((p, out, strength));
        }
        lines.retain(|line| line.points.len() > 1);
        // What was in the way does not cut it off.
        for line in &mut lines {
            let count = line.points.len();
            for (i, (_, _, deep)) in line.points.iter_mut().enumerate() {
                *deep *= ease(i.min(count - 1 - i) as f32 * SPACING);
            }
        }
        lines
    }

    /// The skin of this joint on one side of it, this far along the limb.
    fn skin(&self, rest: &Field, along: f32, toward: Vec3) -> Option<Vec3> {
        let way = self.ways[usize::from(along > 0.0)];
        // The one bone does not end where the other begins, or lines jump there.
        let [before, beyond] = self.ways;
        let turned = before.lerp(beyond, ease(0.5 + along / self.radius));
        let toward = toward.reject_from(turned).try_normalize()?;
        let start = self.at + way * along;
        let close = 2e-3 * self.radius;
        let (mut far, mut before) = (0.0, 0.0);
        while far < FAR * self.radius {
            let inside = -rest.body(start + toward * far);
            if inside < close {
                // Deep in the flesh the way to the skin is only a guess, so it can be past it.
                let mut within = before;
                while inside < -close && far - within > close {
                    let middle = within.midpoint(far);
                    if rest.body(start + toward * middle) < 0.0 {
                        within = middle;
                    } else {
                        far = middle;
                    }
                }
                let p = start + toward * far;
                let bones = bind(rest, p);
                let own = bones.iter().filter(|a| self.bones.contains(&a.bone));
                let own: f32 = own.map(|anchor| anchor.weight).sum();
                let all: f32 = bones.iter().map(|anchor| anchor.weight).sum();
                return (own > OWN * all).then_some(p);
            }
            before = far;
            // No more than a part of the way at once, or it could skip a gap between fingers.
            far += inside.clamp(close, 0.25 * self.radius);
        }
        None
    }
}

impl Line {
    /// Its points, the way out of the skin at each, and the way that the line goes.
    pub fn spots(&self) -> impl Iterator<Item = [Vec3; 3]> {
        self.points.iter().enumerate().map(|(i, (at, out, _))| {
            let next = self.points.get(i + 1).unwrap_or(&self.points[i]);
            let before = &self.points[i.saturating_sub(1)];
            [*at, *out, next.0 - before.0]
        })
    }

    /// The pieces that can matter this close to a place.
    pub fn near(&self, middle: Vec3, reach: f32) -> Vec<usize> {
        let pieces = 0..self.points.len() - 1;
        let is_near = |i: &usize| {
            let (a, b) = (self.points[*i].0, self.points[i + 1].0);
            let out = self.points[*i].1;
            let from = middle - a.midpoint(b);
            from.length() < reach + self.width + 0.5 * a.distance(b)
                && from.dot(out).abs() < reach + 0.5 * self.width
        };
        pieces.filter(is_near).collect()
    }

    /// How far a place on the skin stands out because of these pieces. Below 0 in the line.
    pub fn height(&self, near: &[usize], q: Vec3, voxel: f32) -> f32 {
        let pieces = near.iter().map(|i| {
            let ((a, _, _), (b, _, _)) = (self.points[*i], self.points[i + 1]);
            let t = (q - a).dot(b - a) / (b - a).length_squared().max(1e-20);
            let t = t.clamp(0.0, 1.0);
            (*i, t, q.distance_squared(a.lerp(b, t)))
        });
        let Some((i, t, far)) = pieces.min_by(|a, b| a.2.total_cmp(&b.2)) else {
            return 0.0;
        };
        // Most places are too far from it.
        if far >= 1.25 * self.width * self.width {
            return 0.0;
        }
        let ((a, out, deep), (b, next, deeper)) = (self.points[i], self.points[i + 1]);
        let from = (q - a.lerp(b, t)) / self.width;
        let out = out.lerp(next, t).normalize_or(out);
        let up = from.dot(out);
        if up.abs() >= 0.5 {
            return 0.0;
        }
        let side = (from - out * up).length();
        if side >= 1.0 {
            return 0.0;
        }
        // Not on the other side of something thin.
        let here = ease(1.0 - (up.abs() - 0.2) / 0.3);
        // Rounded at the bottom, by about what the grid can hold.
        let round = 1.5 * voxel / self.width;
        let edge = side.hypot(round) - round;
        let cut = CUT * (-SHARP * edge).exp() * ease(2.0 * (1.0 - side));
        // What the line takes in is what stands up next to it.
        let lip = LIP * ease(1.0 - ((side - 0.5) / 0.4).abs());
        (lip - cut) * here * self.width * (deep + (deeper - deep) * t)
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
    use crate::{Bone, Brush, Clay, Joint, Quat, Scar, mirrored};

    /// Two fingers side by side, bent a little toward the back, with the same creases.
    fn fingers(depth: f32) -> Armature {
        let mut hand = Armature::new("wrist", Joint::new(Vec3::Y * -0.3, 0.05, 0.02));
        for (side, x) in [("left", 0.1), ("right", -0.1)] {
            let mut at = Armature::ROOT;
            let line = [(-0.15, 0.0), (0.0, 0.0), (0.2, -0.05)];
            for (i, (y, z)) in line.into_iter().enumerate() {
                let joint = Joint::new(Vec3::new(x, y, z), 0.04, 0.01);
                at = hand.grow(at, format!("finger_{side}.{i}"), joint, Bone::default());
            }
            let knuckle = hand.find(&format!("finger_{side}.1")).unwrap();
            hand.set_crease(knuckle, depth);
        }
        hand
    }

    fn creased(hand: &Armature, pose: &Pose) -> (Field, Arc<Clay>) {
        let rest = hand.compile().unwrap();
        let mut clay = Clay::new(rest.clone());
        clay.follow(&rest, &[]);
        let clay = Arc::new(clay);
        let mut flesh = hand.compile_posed(pose).unwrap();
        flesh.set_clay(Some(clay.clone()));
        (flesh, clay)
    }

    /// How uneven the skin is next to a joint, on the side where a ray comes from.
    fn dents(bare: &Field, flesh: &Field, from: Vec3) -> f32 {
        let steps = (-60..=60).map(|i| from + Vec3::Y * (5e-4 * i as f32));
        let toward = -Vec3::Z * from.z.signum();
        let depth = steps.map(|from| {
            let [a, b] = [bare, flesh].map(|field| field.raycast(from, toward).unwrap());
            a.distance(b)
        });
        depth.fold(0.0, f32::max)
    }

    #[test]
    fn a_joint_creases_on_both_sides_and_like_its_twin() {
        let bare = fingers(0.0).compile().unwrap();
        let (none, clay) = creased(&fingers(0.0), &Pose::default());
        assert!(clay.is_bare() && none.coat().is_none());
        let mut last = [0.0; 2];
        for depth in [0.4, 1.0] {
            let (flesh, _) = creased(&fingers(depth), &Pose::default());
            let sides = [0.5, -0.5].map(|z| dents(&bare, &flesh, Vec3::new(0.1, 0.0, z)));
            assert!(
                sides[0] > last[0] + 5e-4 && sides[1] > last[1] + 5e-4,
                "{sides:?}"
            );
            // Lines, not a missing chunk.
            assert!(sides.iter().all(|deep| *deep < 0.01), "{sides:?}");
            last = sides;
            for i in 0..200 {
                let turn = i as f32 * 2.4;
                let y = 0.0004 * i as f32 - 0.04;
                let p = Vec3::new(0.1 + 0.04 * turn.sin(), y, 0.04 * turn.cos());
                let [a, b] = [p, mirrored(p)].map(|p| flesh.distance(p).value);
                assert!((a - b).abs() < 6e-4, "{p} {a} {b}");
            }
        }
        // The end of the finger is smooth.
        let (flesh, _) = creased(&fingers(1.0), &Pose::default());
        assert!(dents(&bare, &flesh, Vec3::new(0.1, 0.15, 0.5)) < 1e-4);
    }

    #[test]
    fn creases_stay_as_they_are_in_a_pose_and_under_what_is_sculpted() {
        let hand = fingers(1.0);
        let mut pose = Pose::default();
        let knuckle = hand.find("finger_left.1").unwrap();
        pose.bend(knuckle, Quat::from_rotation_x(-0.8));
        let (flesh, clay) = creased(&hand, &pose);
        assert!(clay.is_creased_like(&flesh, &[]) && clay.holds(&[]));

        let rest = hand.compile().unwrap();
        let mut stroke = Scar::sculpting(Brush::Clay, 0.02, 0.5);
        for i in 0..10 {
            let at = Vec3::new(0.1, 0.003 * i as f32, 0.5);
            stroke.extend(clay.bind(rest.raycast(at, -Vec3::Z).unwrap()));
        }
        let strokes = [vec![stroke]];
        let mut sculpted = Clay::clone(&clay);
        sculpted.follow(&rest, &strokes);
        // Deeper creases on one finger leave all else alone, and going back brings all back.
        let mut deeper = hand.clone();
        deeper.set_crease(knuckle, 0.5);
        let changed = deeper.compile().unwrap();
        assert!(!sculpted.is_creased_like(&changed, &[]));
        assert_eq!(sculpted.is_behind(&changed, &strokes), Some(2));
        let mut other = sculpted.clone();
        other.follow(&changed, &strokes);
        let mut anew = Clay::new(changed.clone());
        anew.follow(&changed, &strokes);
        let worn = |clay: &Clay| {
            let mut flesh = rest.clone();
            flesh.set_clay(Some(Arc::new(clay.clone())));
            flesh
        };
        let [one, two] = [&other, &anew].map(worn);
        for i in 0..100 {
            let p = Vec3::new(0.1, 0.0006 * i as f32 - 0.03, 0.04);
            assert_eq!(one.distance(p).value, two.distance(p).value);
        }
    }
}
