//! What comes along when a joint is stretched: where it is attached, and what is beside it.
//!
//! Pulling a knuckle reshapes the palm. The bones that lie next to its own in one piece of
//! flesh give way, less the further off they are.

use flesh_creature::Shape;
use flesh_kernel::{Armature, Field, JointId, Pose, Vec3};

/// How far from a joint a limb may start to be attached to it, relative to how thick either
/// is there.
const ATTACHED: f32 = 0.5;
/// How far away others still give way, relative to the length of the bone that is pulled.
const REACH: f32 = 1.3;
/// How fast that fades.
const FADE: f32 = 1.2;
/// How far apart two bones may start to lie side by side, relative to that length.
const ASIDE: f32 = 0.5;
/// Up to how much further off than the nearest other joint one still is next to a joint.
const NEXT: f32 = 1.6;
/// How much of the widening a bone at the edge of the flesh gets.
const OUTER: f32 = 0.55;
/// How deep the middle of a limb's root stays under the skin, relative to how thick it is, so
/// that it does not show as a ball.
const SUNK: f32 = 0.7;
/// How much wider one drag makes the flesh at most.
const WIDEST: f32 = 2.5;

fn at(body: &Armature, joint: JointId) -> Vec3 {
    body.joint_at_rest(joint).position
}

/// The joint that has to move for `joint` to move. That is itself, unless it is where a limb
/// starts out of another joint: a finger that is pulled at its root takes the knuckle along.
pub(super) fn attached(body: &Armature, joint: JointId) -> JointId {
    let mut lead = joint;
    while body.is_sprout(lead) {
        let thick = |joint: JointId| body.joint_at_rest(joint).radius;
        let gap = |other: JointId| {
            at(body, other).distance(at(body, lead)) / thick(other).max(thick(lead))
        };
        let ends = body.bone_under(lead);
        let near = ends
            .into_iter()
            .flatten()
            .filter(|end| gap(*end) < ATTACHED);
        match near.min_by(|a, b| gap(*a).total_cmp(&gap(*b))) {
            Some(end) => lead = end,
            None => break,
        }
    }
    lead
}

/// The joints whose bones lie beside the one to `lead`, in one piece of flesh with it.
fn aside(body: &Armature, lead: JointId) -> Vec<JointId> {
    if body.is_sprout(lead) || body.parent_of(lead).is_none() {
        return Vec::new();
    }
    let root = |joint: JointId| body.start_of_bone(joint);
    let length = at(body, lead).distance(root(lead));
    let is_above = |joint: JointId, other: JointId| {
        std::iter::successors(Some(other), |at| body.parent_of(*at)).any(|at| at == joint)
    };
    let limb = |joint: JointId| body.name(joint).rsplit_once('.').map(|name| name.0);
    let piece = |joint: JointId| Some(body.start_of_piece(joint)).filter(|start| *start != joint);
    let is_one = |other: JointId| {
        let is_locked = piece(lead).is_some() && piece(lead) == piece(other);
        let names = limb(lead).zip(limb(other));
        is_locked || names.is_some_and(|(a, b)| a != b && body.is_fused(a, b))
    };
    let joints = body.joints(&Pose::default()).into_iter();
    let others = joints.map(|(joint, _)| joint).filter(|other| {
        !body.is_sprout(*other)
            && !body.is_belly(*other)
            && body.parent_of(*other).is_some()
            && !is_above(*other, lead)
            && !is_above(lead, *other)
            && root(*other).distance(root(lead)) < ASIDE * length
            && is_one(*other)
    });
    others.collect()
}

/// The joints that give way when `lead` moves, and which share of the way they go.
pub(super) fn neighbors(body: &Armature, lead: JointId) -> Vec<(JointId, f32)> {
    let length = at(body, lead).distance(body.start_of_bone(lead));
    let share = |other: JointId| {
        let near = 1.0 - at(body, other).distance(at(body, lead)) / (REACH * length);
        near.max(0.0).powf(FADE)
    };
    let shares = aside(body, lead)
        .into_iter()
        .map(|other| (other, share(other)));
    shares.filter(|(_, share)| *share > 0.02).collect()
}

/// How thick the flesh has to be at some joints to still fill the room between their bones
/// now that they have moved. It gets wider that way and no deeper.
pub(super) fn filled(
    [before, after]: [&Armature; 2],
    lead: JointId,
    others: &[(JointId, f32)],
) -> Vec<(JointId, Shape)> {
    if others.is_empty() {
        return Vec::new();
    }
    let mut all = aside(before, lead);
    all.push(lead);
    let moved = others.iter().map(|(joint, _)| *joint).chain([lead]);
    let shape = |joint: JointId| {
        let away = |other: JointId| at(before, other).distance(at(before, joint));
        let rest = all.iter().copied().filter(|other| *other != joint);
        let nearest = rest.clone().map(away).fold(f32::INFINITY, f32::min);
        let along = (at(before, joint) - before.start_of_bone(joint)).normalize_or_zero();
        let front = before.bone(joint).map_or(Vec3::Z, |bone| bone.front);
        let side = along.cross(front).normalize_or_zero();
        let next = rest.filter(|other| away(*other) < NEXT * nearest);
        let wide =
            |joint: JointId| before.joint_at_rest(joint).radius * before.aspect(joint).sqrt();
        // How much further off the ones on either side are now.
        let mut sides = [None::<f32>; 2];
        for other in next {
            let gap = |body: &Armature| (at(body, other) - at(body, joint)).dot(side);
            // One in front or behind, or in the same flesh, says nothing about the width.
            if gap(before).abs() > 0.5 * (wide(joint) + wide(other)) {
                let wider = gap(after) / gap(before);
                let most = &mut sides[usize::from(gap(before) > 0.0)];
                *most = Some(most.map_or(wider, |most| most.max(wider)));
            }
        }
        let wider = match sides {
            [Some(a), Some(b)] => a.max(b),
            // It would get as much wider on the outside, where there is nothing to fill.
            [Some(wider), None] | [None, Some(wider)] => 1.0 + OUTER * (wider - 1.0),
            [None, None] => 1.0,
        };
        let wider = wider.clamp(1.0 / WIDEST, WIDEST);
        let old = before.aspect(joint);
        let aspect = (old * wider).max(old.min(1.0));
        let radius = before.joint_at_rest(joint).radius * (aspect / old).sqrt();
        (joint, Shape { radius, aspect })
    };
    let shapes = moved.map(shape);
    shapes
        .filter(|(joint, shape)| (shape.aspect / before.aspect(*joint) - 1.0).abs() > 0.01)
        .collect()
}

/// The closest place to `p` for the root of a limb, `radius` thick, that is no further out
/// of the body than it was at `from`. If that was deep inside, it can come most of the way out.
pub(super) fn held_in(skin: &Field, radius: f32, from: Vec3, p: Vec3) -> Vec3 {
    let most = skin.distance(from).value.max(-SUNK * radius);
    let mut p = p;
    for _ in 0..24 {
        let out = skin.distance(p).value - most;
        if out < 1e-4 {
            break;
        }
        let step = 1e-3;
        let slope =
            |way: Vec3| skin.distance(p + way * step).value - skin.distance(p - way * step).value;
        let way = Vec3::new(slope(Vec3::X), slope(Vec3::Y), slope(Vec3::Z));
        let Some(way) = way.try_normalize() else {
            break;
        };
        p -= way * out;
    }
    p
}
