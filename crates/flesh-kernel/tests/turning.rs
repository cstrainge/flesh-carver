//! Joints that are locked, or only turn so far.

use flesh_kernel::{
    Armature, Bone, Joint, JointId, Pose, Quat, Sway, Turning, Vec3, mirrored, mirrored_turn,
};

const FACING: Vec3 = Vec3::NEG_Z;

fn hinge(way: f32, range: [f32; 2]) -> Turning {
    Turning::Hinge {
        way,
        range,
        give: [0.0; 2],
        twist: [0.0; 2],
        follows: false,
    }
}

fn cone(width: f32, way: f32, lean: f32) -> Turning {
    Turning::Cone {
        width,
        way,
        lean,
        twist: Turning::even(0.5),
    }
}

/// Belly, chest, neck, and an arm on the side of the chest: shoulder blade, shoulder,
/// elbow, wrist.
fn body() -> (Armature, [JointId; 7]) {
    let joint = |x, y, z| Joint::new(Vec3::new(x, y, z), 0.04, 0.02);
    let mut body = Armature::new("belly", joint(0.0, 0.0, 0.0));
    let belly = Armature::ROOT;
    let chest = body.grow(belly, "chest", joint(0.0, 0.4, 0.0), Bone::default());
    let neck = body.grow(chest, "neck", joint(0.0, 0.6, 0.0), Bone::default());
    let blade = body.sprout(chest, None, "blade", joint(0.05, 0.45, 0.0));
    let shoulder = body.grow(blade, "shoulder", joint(0.2, 0.45, 0.0), Bone::default());
    let elbow = body.grow(shoulder, "elbow", joint(0.45, 0.45, 0.0), Bone::default());
    let wrist = body.grow(elbow, "wrist", joint(0.7, 0.45, 0.03), Bone::default());
    (body, [belly, chest, neck, blade, shoulder, elbow, wrist])
}

fn places(body: &Armature, pose: &Pose) -> Vec<Vec3> {
    body.joints(pose).into_iter().map(|(_, at)| at).collect()
}

#[test]
fn a_locked_joint_passes_the_pull_on() {
    let (mut body, [_, chest, _, blade, shoulder, elbow, _]) = body();
    let to = Vec3::new(0.1, 0.2, 0.0);
    let free = body.reach(&Pose::default(), shoulder, to, FACING);
    assert_ne!(free.rotation(blade), Quat::IDENTITY);

    body.set_turning(blade, Turning::Locked);
    let pose = body.reach(&Pose::default(), shoulder, to, FACING);
    assert_eq!(pose.rotation(blade), Quat::IDENTITY);
    assert_ne!(pose.rotation(chest), Quat::IDENTITY);
    // The arm still swings from there.
    let pose = body.reach(&Pose::default(), elbow, Vec3::new(0.2, 0.2, 0.0), FACING);
    assert_ne!(pose.rotation(shoulder), Quat::IDENTITY);
    assert!(places(&body, &pose)[elbow_index()].distance(Vec3::new(0.2, 0.2, 0.0)) < 2e-3);
}

fn elbow_index() -> usize {
    5
}

#[test]
fn a_joint_locks_the_way_it_is_posed() {
    let (mut body, [.., shoulder, elbow, wrist]) = body();
    let turn = Quat::from_rotation_y(-0.8);
    let mut pose = Pose::default();
    pose.bend(elbow, turn);
    body.set_turning(elbow, Turning::Locked);
    assert_eq!(body.settled(&pose).rotation(elbow), turn);
    let apart = |pose: &Pose| {
        let at = places(&body, pose);
        at[4].distance(at[6])
    };
    let before = apart(&pose);
    let pose = body.reach(&pose, wrist, Vec3::new(0.3, 0.8, 0.1), FACING);
    assert_eq!(pose.rotation(elbow), turn);
    assert_ne!(pose.rotation(shoulder), Quat::IDENTITY);
    assert!((apart(&pose) - before).abs() < 1e-5);
}

#[test]
fn nothing_moves_if_all_is_locked() {
    let (mut body, joints) = body();
    let [belly, chest, _, blade, shoulder, ..] = joints;
    assert!(body.can_reach(shoulder));
    for joint in [belly, chest, blade] {
        body.set_turning(joint, Turning::Locked);
    }
    assert!(!body.can_reach(shoulder));
    let pose = body.reach(&Pose::default(), shoulder, Vec3::ZERO, FACING);
    assert_eq!(places(&body, &pose), places(&body, &Pose::default()));
}

#[test]
fn a_solid_shoulder_leaves_the_arm_free() {
    let (mut body, [belly, chest, neck, blade, shoulder, elbow, _]) = body();
    assert_eq!(
        body.joints_between(&[chest, blade, shoulder]),
        [chest, blade]
    );
    assert_eq!(body.joints_between(&[neck, shoulder]), [chest, blade]);
    assert_eq!(body.joints_between(&[elbow, shoulder]), [shoulder]);
    assert_eq!(body.joints_between(&[elbow]), []);

    assert_eq!(body.start_of_piece(shoulder), shoulder);
    for joint in [chest, blade] {
        body.set_turning(joint, Turning::Locked);
    }
    assert_eq!(body.start_of_piece(shoulder), chest);
    assert_eq!(body.start_of_piece(neck), chest);
    assert_eq!(body.start_of_piece(elbow), elbow);
    assert_eq!(body.start_of_piece(belly), belly);
}

#[test]
fn a_hinge_only_turns_its_own_way() {
    let (mut body, [.., elbow, wrist]) = body();
    let up = body.way_toward(elbow, Vec3::Y);
    let (way, range) = (up, [-0.2, 1.2]);
    body.set_turning(elbow, hinge(way, range));
    assert!(body.toward(elbow, way).dot(Vec3::Y) > 0.99);
    let hinge = body.hinge(elbow).unwrap();
    for (to, stop) in [
        (Vec3::new(0.45, 0.9, 0.0), 1.2),
        (Vec3::new(0.45, 0.0, 0.0), -0.2),
    ] {
        // However it is turned, only what the hinge can do is left.
        let swing = (to - Vec3::new(0.45, 0.45, 0.0)).normalize();
        let mut pose = Pose::default();
        pose.bend(elbow, Quat::from_rotation_arc(Vec3::X, swing));
        let held = body.settled(&pose).rotation(elbow);
        assert!((hinge.angle(held) - stop).abs() < 1e-3, "{held}");
        assert!(held.xyz().cross(hinge.axis).length() < 1e-4);
    }
    let pulls = [Vec3::new(0.3, 0.8, 0.2), Vec3::new(0.5, 0.0, -0.3)];
    for to in pulls {
        let pose = body.reach(&Pose::default(), wrist, to, FACING);
        let angle = hinge.angle(pose.rotation(elbow));
        assert!((-0.2001..=1.2001).contains(&angle), "{angle}");
    }
}

#[test]
fn a_cone_stops_at_its_edge() {
    let (mut body, [.., blade, shoulder, elbow, _]) = body();
    body.set_turning(blade, Turning::Locked);
    let way = body.way_toward(shoulder, Vec3::Y);
    let (width, lean) = (0.7, 0.4);
    body.set_turning(shoulder, cone(width, way, lean));
    let middle = Vec3::new(0.4_f32.cos(), 0.4_f32.sin(), 0.0);
    let arm = |pose: &Pose| {
        let at = places(&body, pose);
        (at[elbow_index()] - at[4]).normalize()
    };
    for turn in [
        Quat::from_rotation_z(3.0),
        Quat::from_rotation_z(-1.5),
        Quat::from_rotation_y(1.9),
        Quat::from_rotation_x(2.5),
        Quat::from_rotation_y(-2.0) * Quat::from_rotation_x(-3.0),
    ] {
        let mut pose = Pose::default();
        pose.bend(shoulder, turn);
        let away = arm(&pose).angle_between(middle);
        assert!(away < width + 1e-3, "{away}");
        let once = body.settled(&pose);
        // It can tell which joint that was, and how far that got.
        let short = body.cut_short(&pose);
        assert_eq!(short, [(shoulder, [turn, once.rotation(shoulder)])]);
        assert!(body.cut_short(&once).is_empty());
        let twice = body.settled(&once);
        let [once, twice] = [once, twice].map(|pose| pose.rotation(shoulder));
        assert!(once.angle_between(twice) < 1e-3, "{once} {twice}");
    }
    // It goes as far as it can, and gets there from anywhere inside.
    let up = Vec3::new(0.2, 0.7, 0.0);
    let mut pose = Pose::default();
    for _ in 0..3 {
        pose = body.reach(&pose, elbow, up, FACING);
    }
    let away = arm(&pose).angle_between(middle);
    assert!((away - width).abs() < 0.02, "{away}");
    let inside = Vec3::new(0.2, 0.45, 0.0) + Quat::from_rotation_z(0.9) * (0.25 * Vec3::X);
    let pose = body.reach(&pose, elbow, inside, FACING);
    let missed = places(&body, &pose)[elbow_index()].distance(inside);
    assert!(missed < 2e-3, "{missed}");
}

#[test]
fn rest_is_always_allowed() {
    let nan = f32::NAN;
    for turning in [
        hinge(9.0, [0.5, -0.5]),
        hinge(nan, [nan, 9.0]),
        cone(0.3, -9.0, 2.0),
        cone(0.0, 0.0, 0.0),
    ] {
        let (mut body, [.., shoulder, _, _]) = body();
        body.set_turning(shoulder, turning);
        assert_eq!(body.turning(shoulder), body.turning(shoulder).tidy());
        let rest = body.settled(&Pose::default());
        assert!(rest.rotation(shoulder).angle_between(Quat::IDENTITY) < 1e-4);
        body.compile().unwrap();
    }
}

#[test]
fn limits_hold_on_the_other_side_too() {
    let (mut left, [.., shoulder, elbow, _]) = body();
    let mut right = Armature::new("belly", left.joint_at_rest(Armature::ROOT));
    for (joint, _) in left.joints(&Pose::default()).into_iter().skip(1) {
        let mut at = left.joint_at_rest(joint);
        at.position = mirrored(at.position);
        let parent = left.parent_of(joint).unwrap();
        if left.is_sprout(joint) {
            right.sprout(parent, None, left.name(joint), at);
        } else {
            right.grow(parent, left.name(joint), at, Bone::default());
        }
    }
    let a_cone = cone(0.8, 1.0, 0.5);
    let a_hinge = hinge(2.0, [-0.1, 1.0]);
    for (joint, turning) in [(shoulder, a_cone), (elbow, a_hinge)] {
        left.set_turning(joint, turning);
        right.set_turning(joint, turning.mirrored());
        for turn in [
            Quat::from_rotation_z(1.7),
            Quat::from_rotation_y(-1.4),
            Quat::from_rotation_y(1.4) * Quat::from_rotation_x(0.4),
        ] {
            let [mut a, mut b] = [Pose::default(), Pose::default()];
            a.bend(joint, turn);
            b.bend(joint, mirrored_turn(turn));
            for (a, b) in places(&left, &a).iter().zip(places(&right, &b)) {
                assert!(mirrored(*a).distance(b) < 1e-4, "{a} {b}");
            }
        }
    }
}

#[test]
fn a_locked_joint_does_not_swing() {
    let (mut body, [.., shoulder, elbow, _]) = body();
    body.set_loose(shoulder, 1.0);
    let swings = |body: &Armature| {
        let mut sway = Sway::default();
        let mut pose = Pose::default();
        for i in 0..10 {
            pose.bend(Armature::ROOT, Quat::from_rotation_z(0.05 * i as f32));
            let flesh = body.compile_posed(&pose).unwrap();
            sway.advance(body, &pose, &flesh, None, 0.03);
        }
        sway.pose(body, &pose).rotation(elbow) != Quat::IDENTITY
    };
    assert!(swings(&body));
    body.set_turning(elbow, Turning::Locked);
    assert!(!swings(&body));
}

#[test]
fn limits_keep_their_meaning_when_the_limb_is_moved() {
    let (mut body, [.., shoulder, elbow, wrist]) = body();
    let way = body.way_toward(elbow, Vec3::Z);
    let range = [0.0, 1.0];
    body.set_turning(elbow, hinge(way, range));
    let to = Vec3::new(0.2, 0.2, 0.0);
    body.move_joint(&Pose::default(), elbow, to, flesh_kernel::Follow::Limb);
    let [along, _] = body.limb_beyond(elbow);
    let hinge = body.hinge(elbow).unwrap();
    assert!(hinge.axis.dot(along).abs() < 1e-5);
    // It still closes to the front.
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_axis_angle(hinge.axis, 0.5));
    let at = |pose: &Pose| places(&body, pose)[6];
    assert!(at(&pose).z > at(&Pose::default()).z + 0.05);
    assert!(body.turns(shoulder) && !body.turns(wrist));
}

/// A forearm: a joint partway along it that hardly bends, and turns about itself.
#[test]
fn a_forearm_twists_and_does_not_bend() {
    let (mut body, [.., elbow, wrist]) = body();
    let at = Joint::new(Vec3::new(0.7, 0.55, 0.03), 0.02, 0.01);
    let thumb = body.grow(wrist, "thumb", at, Bone::default());
    let turning = Turning::Cone {
        width: 0.0,
        way: 0.0,
        lean: 0.0,
        twist: Turning::even(1.4),
    };
    body.set_turning(elbow, turning);
    let [along, _] = body.limb_beyond(elbow);
    let rest = places(&body, &Pose::default());
    for (asked, given) in [(0.9, 0.9), (2.0, 1.4), (-3.0, -1.4)] {
        let mut pose = Pose::default();
        pose.bend(elbow, Quat::from_axis_angle(along, asked));
        let now = places(&body, &pose);
        assert!(now[6].distance(rest[6]) < 1e-4, "the wrist stays");
        let turned = Quat::from_axis_angle(along, given);
        let thumb = rest[5] + turned * (body.joint_at_rest(thumb).position - rest[5]);
        assert!(now[7].distance(thumb) < 1e-4, "{asked}");
    }
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_z(1.0));
    assert!(places(&body, &pose)[6].distance(rest[6]) < 1e-4);
}

/// A knee: it closes far, and only gives a little to the side and about itself.
#[test]
fn a_knee_is_nearly_a_hinge() {
    let (mut body, [.., blade, shoulder, elbow, wrist]) = body();
    let way = body.way_toward(elbow, Vec3::Y);
    let turning = Turning::Hinge {
        way,
        range: [0.0, 2.3],
        give: Turning::even(0.1),
        twist: Turning::even(0.15),
        follows: false,
    };
    body.set_turning(elbow, turning);
    body.set_turning(blade, Turning::Locked);
    body.set_turning(shoulder, Turning::Locked);
    let [along, _] = body.limb_beyond(elbow);
    let toward = body.toward(elbow, way);
    let axis = along.cross(toward);
    let from = body.joint_at_rest(elbow).position;
    let length = body.joint_at_rest(wrist).position.distance(from);
    let lies = |pose: &Pose| {
        let way = (places(&body, pose)[6] - from).normalize();
        let bent = way.dot(toward).atan2(way.dot(along));
        (bent, way.dot(axis).asin())
    };
    let shin = |bent: f32, aside: f32| {
        Quat::from_axis_angle(axis, bent) * (along * aside.cos() + axis * aside.sin())
    };
    // Within its room it goes where it is pulled, and past it as near as it gets.
    for (goal, end) in [
        ((1.0, 0.08), (1.0, 0.08)),
        ((2.0, 0.0), (2.0, 0.0)),
        ((1.2, 0.5), (1.2, 0.1)),
        ((-0.6, 0.0), (0.0, 0.0)),
    ] {
        let to = from + length * shin(goal.0, goal.1);
        let pose = body.reach(&Pose::default(), wrist, to, FACING);
        let (bent, aside) = lies(&pose);
        let off = (bent - end.0).abs().max((aside - end.1).abs());
        assert!(off < 0.03, "{goal:?}: {bent} {aside}");
    }
    for turn in [Quat::from_rotation_x(2.0), Quat::from_rotation_y(-2.0)] {
        let mut pose = Pose::default();
        pose.bend(elbow, turn);
        let once = body.settled(&pose);
        let twice = body.settled(&once).rotation(elbow);
        assert!(once.rotation(elbow).angle_between(twice) < 1e-3);
        assert!(lies(&pose).1.abs() < 0.101);
    }
}

/// A spine: one pull is shared by many joints, none of which goes far.
#[test]
fn a_spine_shares_a_bend() {
    let mut spine = Armature::new("0", Joint::new(Vec3::ZERO, 0.05, 0.02));
    let mut joints = vec![Armature::ROOT];
    for i in 1..=12 {
        let at = Joint::new(Vec3::Y * 0.05 * i as f32, 0.05, 0.02);
        joints.push(spine.grow(joints[i - 1], i.to_string(), at, Bone::default()));
    }
    let most = 0.2;
    for joint in &joints[..12] {
        spine.set_turning(*joint, cone(most, 0.0, 0.0));
    }
    let head = joints[12];
    let to = Vec3::new(0.3, 0.42, 0.0);
    let pose = spine.reach(&Pose::default(), head, to, FACING);
    let at = places(&spine, &pose)[12];
    assert!(at.distance(to) < 5e-3, "{at}");
    let bends = joints[..12].iter();
    let bends: Vec<_> = bends
        .map(|joint| pose.rotation(*joint).angle_between(Quat::IDENTITY))
        .collect();
    assert!(bends.iter().all(|bend| *bend < most + 1e-3), "{bends:?}");
    assert!(
        bends.iter().filter(|bend| **bend > 0.03).count() >= 6,
        "{bends:?}"
    );
}

/// A shoulder: the blade turns about the middle of the ribs, so it stays as far from them
/// as it goes over them, and the arm goes on from there.
#[test]
fn a_blade_glides_around_the_ribs_before_the_arm_stops() {
    let (mut body, [_, _, _, blade, shoulder, elbow, _]) = body();
    body.set_turning(blade, cone(0.5, 0.0, 0.0));
    body.set_turning(shoulder, cone(1.0, 0.0, 0.0));
    let up = Vec3::new(0.1, 1.2, 0.0);
    let mut pose = Pose::default();
    for _ in 0..3 {
        pose = body.reach(&pose, elbow, up, FACING);
    }
    let at = places(&body, &pose);
    let rest = places(&body, &Pose::default());
    assert!((at[4].distance(at[3]) - rest[4].distance(rest[3])).abs() < 1e-5);
    let blade = (at[4] - at[3]).angle_between(rest[4] - rest[3]);
    let arm = (at[5] - at[4]).angle_between(rest[5] - rest[4]);
    // Together they lift the arm further than either could.
    assert!(blade > 0.4 && arm > 1.3, "{blade} {arm}");
}

#[test]
fn a_hinge_that_bends_straight_back_is_tidy() {
    use std::f32::consts::PI;
    for way in [PI, -PI, 3.0 * PI, -3.0 * PI, 1.5 * PI] {
        let hinge = Turning::Hinge {
            way,
            range: [-0.5, 1.0],
            give: [0.0; 2],
            twist: [0.0; 2],
            follows: false,
        };
        assert_eq!(hinge.tidy(), hinge.tidy().tidy(), "{way}");
        assert_eq!(hinge.mirrored(), hinge.mirrored().tidy(), "{way}");
    }
}

/// A wrist bends toward the palm, wherever the arm has turned that to.
#[test]
fn a_bend_turns_along_with_the_twist() {
    let (mut body, [.., shoulder, elbow, wrist]) = body();
    let at = Joint::new(Vec3::new(0.85, 0.45, 0.03), 0.03, 0.02);
    let hand = body.grow(wrist, "hand", at, Bone::default());
    let way = body.way_toward(wrist, Vec3::Y);
    let hinge = |follows: bool| Turning::Hinge {
        way,
        range: [-1.0, 1.2],
        give: Turning::even(0.3),
        twist: Turning::even(1.4),
        follows,
    };
    let [along, _] = body.limb_beyond(wrist);
    let toward = body.toward(wrist, way);
    let about = |joint: JointId, angle: f32| {
        let [along, _] = body.limb_beyond(joint);
        Quat::from_axis_angle(along, angle)
    };
    let mut twisted = Pose::default();
    twisted.bend(shoulder, about(shoulder, 0.9));
    twisted.bend(elbow, about(elbow, -0.7));
    for before in [Pose::default(), twisted] {
        for twist in [-1.3, -0.4, 0.0, 0.8, 1.4] {
            for bent in [-1.0, -0.5, 0.6, 1.2] {
                let mut body = body.clone();
                body.set_turning(wrist, hinge(true));
                let own = about(wrist, twist);
                let turn = body.turned_further(wrist, own, [bent, 0.0, 0.0]);
                let mut pose = before.clone();
                pose.bend(wrist, turn);
                assert!(body.allows(&pose, wrist, turn), "{twist} {bent}");
                // All that turns before it goes for the palm as well.
                let outer = body.turn_before(&pose, wrist) * own;
                let wanted = outer * (along * bent.cos() + toward * bent.sin());
                let places = body.joints(&pose);
                let place = |joint| places.iter().find(|(other, _)| *other == joint).unwrap().1;
                let is = (place(hand) - place(wrist)).normalize();
                assert!(
                    is.angle_between(wanted) < 2e-3,
                    "{twist} {bent}: {is} {wanted}"
                );
                assert!((body.twist(wrist, turn) - twist).abs() < 1e-3);
                // And it stops as far that way as it does untwisted.
                let more = body.turned_further(wrist, turn, [bent.signum(), 0.0, 0.0]);
                pose.bend(wrist, more);
                let held = body.settled(&pose).rotation(wrist);
                let stop = if bent > 0.0 { 1.2 } else { -1.0 };
                let stop = own * Quat::from_axis_angle(along.cross(toward), stop);
                assert!(held.angle_between(stop) < 2e-3, "{twist} {bent}");
                // An elbow keeps bending the way that it did.
                body.set_turning(wrist, hinge(false));
                let elbow = body.turned_further(wrist, own, [bent, 0.0, 0.0]) * along;
                let wanted = along * bent.cos() + toward * bent.sin();
                assert!(elbow.angle_between(wanted) < 2e-3);
            }
        }
    }
}

#[test]
fn a_twisted_joint_holds_whatever_is_asked_of_it() {
    let (mut body, [.., elbow, _]) = body();
    for follows in [true, false] {
        body.set_turning(
            elbow,
            Turning::Hinge {
                way: 0.7,
                range: [-1.0, 1.2],
                give: Turning::even(0.3),
                twist: Turning::even(1.4),
                follows,
            },
        );
        for i in 0..2000 {
            let part = |step: f32| (i as f32 * step).fract() - 0.5;
            let turn = Quat::from_xyzw(part(0.618), part(0.414), part(0.732), part(0.236));
            let mut pose = Pose::default();
            pose.bend(elbow, turn.normalize());
            let once = body.settled(&pose);
            let held = once.rotation(elbow);
            let again = body.settled(&once).rotation(elbow);
            assert!(
                held.is_finite() && held.angle_between(again) < 2e-3,
                "{follows} {i}"
            );
            assert!(body.twist(elbow, held).abs() < 1.401, "{follows} {i}");
        }
    }
}

/// The limits of the joint on the other side are its mirror image: what one of them can do,
/// the other one can in the mirror.
#[test]
fn each_side_has_its_own_limit_and_a_mirror_swaps_them() {
    let mut body = Armature::new("root", Joint::new(Vec3::ZERO, 0.05, 0.02));
    let joint = |x: f32, y: f32| Joint::new(Vec3::new(x, y, 0.0), 0.04, 0.02);
    let [left, right] = [1.0, -1.0].map(|side: f32| {
        let name = if side > 0.0 { "left" } else { "right" };
        let elbow = body.grow(
            Armature::ROOT,
            name,
            joint(0.3 * side, 0.1),
            Bone::default(),
        );
        body.grow(
            elbow,
            format!("{name}.end"),
            joint(0.6 * side, 0.15),
            Bone::default(),
        );
        elbow
    });
    for follows in [true, false] {
        let turning = Turning::Hinge {
            way: 0.7,
            range: [-0.8, 1.1],
            give: [-0.2, 0.5],
            twist: [-0.3, 1.2],
            follows,
        };
        body.set_turning(left, turning);
        body.set_turning(right, turning.mirrored());
        let held = |body: &Armature, joint, by: [f32; 3]| {
            let turn = body.turned_further(joint, Quat::IDENTITY, by);
            let mut pose = Pose::default();
            pose.bend(joint, turn);
            let turn = body.settled(&pose).rotation(joint);
            (turn, body.turn_parts(joint, turn, body.turning(joint)))
        };
        for (by, least) in [(-1.0, [-0.2, -0.3]), (1.0, [0.5, 1.2])] {
            let (_, [_, aside, _]) = held(&body, left, [0.0, by, 0.0]);
            assert!((aside - least[0]).abs() < 1e-3, "{follows} {by}: {aside}");
            let (_, [.., twist]) = held(&body, left, [0.0, 0.0, 1.5 * by]);
            assert!((twist - least[1]).abs() < 1e-3, "{follows} {by}: {twist}");
        }
        for by in [[0.4, 0.4, 1.0], [-0.5, -0.4, -1.0], [0.9, 0.3, -0.2]] {
            let (turn, _) = held(&body, left, by);
            let twin = flesh_kernel::mirrored_turn(turn);
            assert!(
                body.allows(&Pose::default(), right, twin),
                "{follows} {by:?}"
            );
        }
    }
}
