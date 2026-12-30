//! Flesh that is connected melts together. All other flesh touches.

use flesh_kernel::{
    Armature, Bone, CrossSection, Field, Joint, JointId, Pose, Quat, Scar, Vec3, smooth_min,
};

/// A torso with two legs from its lower end that hang down `gap` apart.
fn legs(gap: f32) -> (Armature, [JointId; 2]) {
    let joint = |x, y, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.05);
    let mut body = Armature::new("body.0", joint(0.0, 0.0, 0.14));
    let chest = body.grow(
        Armature::ROOT,
        "body.1",
        joint(0.0, 0.5, 0.14),
        Bone::default(),
    );
    let hips = [-1.0, 1.0].map(|side| {
        let name = if side < 0.0 { "leg_left" } else { "leg_right" };
        let x = side * (0.1 + 0.5 * gap);
        let place = Some((chest, 0.0));
        let hip = joint(x, -0.06, 0.1);
        let hip = body.sprout(Armature::ROOT, place, format!("{name}.0"), hip);
        let knee = body.grow(
            hip,
            format!("{name}.1"),
            joint(x, -0.45, 0.09),
            Bone::default(),
        );
        body.grow(
            knee,
            format!("{name}.2"),
            joint(x, -0.85, 0.05),
            Bone::default(),
        );
        hip
    });
    (body, hips)
}

/// How deep the skin lies behind the front of the legs, right between them.
fn groove(field: &Field, y: f32) -> f32 {
    let front = |x: f32| {
        let hit = field.raycast(Vec3::new(x, y, 1.0), Vec3::NEG_Z);
        hit.map_or(-1.0, |p| p.z)
    };
    front(0.1) - front(0.0)
}

/// The slope of the skin on one side of the middle and on the other.
fn corner(field: &Field, y: f32) -> f32 {
    let front = |x: f32| field.raycast(Vec3::new(x, y, 1.0), Vec3::NEG_Z).unwrap().z;
    let h = 0.003;
    (front(-2.0 * h) - front(-h) + front(2.0 * h) - front(h)) / h
}

#[test]
fn thighs_touch_and_do_not_melt() {
    let (mut body, _) = legs(-0.03);
    let apart = body.compile().unwrap();
    assert!(corner(&apart, -0.4) > 0.4, "{}", corner(&apart, -0.4));
    assert!(!apart.meetings().is_empty());
    // Where they come out of the body they do melt.
    assert!(corner(&apart, -0.1) < 0.2, "{}", corner(&apart, -0.1));

    body.set_fused("leg_right", "leg_left", true);
    let fused = body.compile().unwrap();
    assert!(corner(&fused, -0.4) < 0.25 * corner(&apart, -0.4));
    assert!(groove(&fused, -0.4) < groove(&apart, -0.4));
    assert!(fused.contacts().is_empty());
    body.set_fused("leg_left", "leg_right", false);
    assert!(body.fuses().is_empty());
}

/// The two legs swung this far toward each other.
fn swung(gap: f32, angle: f32) -> Field {
    let (body, [left, right]) = legs(gap);
    let mut pose = Pose::default();
    pose.bend(left, Quat::from_rotation_z(angle));
    pose.bend(right, Quat::from_rotation_z(-angle));
    body.compile_posed(&pose).unwrap()
}

/// How far the front of a leg stands out, seen from the middle of that leg.
fn beside(field: &Field, middle: f32) -> f32 {
    let from = Vec3::new(middle - 0.055, -0.4, 1.0);
    field.raycast(from, Vec3::NEG_Z).unwrap().z
}

#[test]
fn what_is_squeezed_bulges_beside_the_crease() {
    let (wide, close) = (swung(0.3, 0.15), swung(0.05, 0.15));
    let inward = 0.34 * 0.15_f32.sin();
    let (far, near) = (0.25 - inward, 0.125 - inward);
    assert!(beside(&close, near) > beside(&wide, far) + 0.004);
}

/// A body built out of limbs that overlap looks the way it was built. Only what a pose adds
/// to the overlap is squeezed out.
#[test]
fn limbs_that_overlap_at_rest_do_not_push_each_other_out() {
    for overlap in [0.03, 0.05, 0.09] {
        let field = swung(-overlap, 0.0);
        assert!(!field.meetings().is_empty());
        assert!(field.contacts().is_empty(), "{overlap}");
        let alone = beside(&swung(0.3, 0.0), 0.25);
        let built = beside(&field, 0.1 - 0.5 * overlap);
        assert!((built - alone).abs() < 1e-3, "{built} and {alone}");
    }
    // Swung closer it comes on from nothing.
    let height = |angle: f32| {
        let field = swung(-0.02, angle);
        field.contacts().first().map_or(0.0, |fold| fold.height)
    };
    let heights: Vec<_> = (0..20).map(|i| height(i as f32 * 0.005)).collect();
    assert_eq!(heights[0], 0.0);
    assert!(heights[1] < 0.004, "{heights:?}");
    let falls = |pair: &[f32]| pair[1] < pair[0] - 1e-6;
    assert!(!heights.windows(2).any(falls), "{heights:?}");
    assert!(heights[19] > 0.01, "{heights:?}");
}

#[test]
fn nothing_changes_while_nothing_touches() {
    let (body, _) = legs(0.25);
    let field = body.compile().unwrap();
    assert!(field.contacts().is_empty());
}

/// Two legs swinging into each other must close the gap without a jump.
#[test]
fn contact_comes_on_smoothly() {
    let (body, [left, right]) = legs(0.12);
    let look = |angle: f32| {
        let mut pose = Pose::default();
        pose.bend(left, Quat::from_rotation_z(angle));
        pose.bend(right, Quat::from_rotation_z(-angle));
        body.compile_posed(&pose).unwrap()
    };
    let probes: Vec<Vec3> = (0..300)
        .map(|i| {
            let i = i as f32;
            let (x, z) = ((i * 0.73).sin() * 0.2, (i * 1.37).cos() * 0.12);
            Vec3::new(x, -0.05 - i * 0.0027, z)
        })
        .collect();
    let step = 0.0005;
    let mut before = look(0.0);
    let mut touched = false;
    for i in 1..600 {
        let after = look(i as f32 * step);
        touched |= !after.contacts().is_empty();
        for p in &probes {
            let (a, b) = (before.distance(*p).value, after.distance(*p).value);
            // Far inside it does not matter.
            if a.abs().min(b.abs()) < 0.02 {
                assert!((a - b).abs() < 0.004, "{a} to {b} at {p} and step {i}");
            }
        }
        before = after;
    }
    assert!(touched);
}

/// Far from the root, a limb that leans back on the body must not fuse with it.
#[test]
fn an_arm_hangs_beside_a_wide_flat_torso() {
    let mut body = Armature::new("body.0", Joint::new(Vec3::ZERO, 0.12, 0.06));
    let wide = Bone {
        sections: [CrossSection::new(2.0, 0.0, 0.0); 2],
        ..Bone::default()
    };
    let chest = Joint::new(Vec3::Y * 0.6, 0.12, 0.06);
    let chest = body.grow(Armature::ROOT, "body.1", chest, wide);
    let half = 0.12 * 2.0f32.sqrt();
    let shoulder = Joint::new(Vec3::new(half, 0.55, 0.0), 0.06, 0.05);
    let shoulder = body.sprout(Armature::ROOT, Some((chest, 0.9)), "arm.0", shoulder);
    let hand = Joint::new(Vec3::new(half + 0.045, 0.05, 0.0), 0.05, 0.03);
    body.grow(shoulder, "arm.1", hand, Bone::default());
    let field = body.compile().unwrap();
    assert!(!field.meetings().is_empty());
    let mut fused = body.clone();
    fused.set_fused("arm", "body", true);
    let fused = fused.compile().unwrap();
    // The sharpest corner on the way from one to the other.
    let sharpest = |field: &Field| {
        let at = |i: i32| {
            let from = Vec3::new(half - 0.03 + i as f32 * 0.002, 0.25, 1.0);
            field.raycast(from, Vec3::NEG_Z).unwrap().z
        };
        let corners = (0..40).map(|i| (at(i) - 2.0 * at(i + 1) + at(i + 2)) / 0.002);
        corners.fold(0.0, f32::max)
    };
    let [touching, melted] = [sharpest(&field), sharpest(&fused)];
    assert!(touching > 2.0 * melted, "{touching} and {melted}");
}

#[test]
fn groups_agree_with_blending_every_part() {
    let (body, [left, right]) = legs(0.0);
    let mut pose = Pose::default();
    pose.bend(left, Quat::from_rotation_z(0.12));
    pose.bend(right, Quat::from_rotation_z(-0.1));
    let field = body.compile_posed(&pose).unwrap();
    assert!(field.groups().len() > 1);
    let whole = |group: &[flesh_kernel::Member], p: Vec3| {
        let mut parts = group.iter().map(|member| {
            assert!(member.span[1] > member.span[0]);
            (&field.parts()[member.part], member.span)
        });
        let cut = |(part, [_, to]): (&flesh_kernel::Part, [f32; 2])| {
            let bone = &part.posed;
            let ends = [bone.start(), bone.start().lerp(bone.end(), to)];
            let [r0, r1] = bone.radii();
            let [_, _, front] = bone.frame();
            let shorter = flesh_kernel::TaperedCapsule::new(
                ends[0],
                ends[1],
                r0,
                r0 + (r1 - r0) * to,
                front,
                bone.sections(),
            );
            shorter.distance(p)
        };
        let first = cut(parts.next().unwrap());
        parts.fold(first, |total, (part, span)| {
            // Where a limb roots, all of the corner fills up.
            let ball = match part.rooting {
                flesh_kernel::Rooting::Melts => 1e6,
                _ => part.posed.start_ball(p),
            };
            smooth_min(total, cut((part, span)), part.softness, ball).distance
        })
    };
    let (center, radius) = field.bounding_sphere();
    for i in 0..4000 {
        let i = i as f32;
        let way = Vec3::new((i * 0.7).sin(), (i * 0.31).cos(), (i * 1.9).sin());
        let p = center + way * radius;
        let groups = field.groups().iter().map(|group| whole(group, p).value);
        let nearest = groups.fold(f32::INFINITY, f32::min);
        let contacts = field.contacts().iter().map(|c| c.relief(p).powi(4));
        let nearest = nearest - contacts.sum::<f32>().sqrt().sqrt();
        let value = field.distance(p).value;
        assert!(
            (value - nearest).abs() < 1e-4,
            "{value} and {nearest} at {p}"
        );
    }
}

#[test]
fn a_ray_does_not_jump_through_a_contact() {
    let (body, _) = legs(-0.05);
    let field = body.compile().unwrap();
    for i in 0..2000 {
        let i = i as f32;
        let p = Vec3::new(
            (i * 0.7).sin() * 0.3,
            -0.4 + (i * 0.31).cos() * 0.4,
            0.2 * (i * 1.3).sin(),
        );
        let way = Vec3::new((i * 1.1).cos(), (i * 0.9).sin(), (i * 0.37).cos()).normalize();
        let h = 1e-3;
        let (a, b) = (field.distance(p), field.distance(p + way * h));
        assert!((a.value - b.value).abs() <= a.slope * h * 1.01 + 1e-5);
    }
}

#[test]
fn a_scar_does_not_cross_to_flesh_that_only_touches() {
    let (body, _) = legs(-0.03);
    let field = body.compile().unwrap();
    let on = |x: f32, y: f32| field.raycast(Vec3::new(x, y, 1.0), Vec3::NEG_Z).unwrap();
    let mut scar = Scar::new(0.01);
    assert!(scar.push(&field, on(-0.1, -0.4)));
    assert!(scar.push(&field, on(-0.05, -0.4)));
    assert!(!scar.push(&field, on(0.05, -0.4)));
    // From the hip to the belly is all one piece.
    let mut scar = Scar::new(0.01);
    for i in 0..30 {
        assert!(scar.push(&field, on(0.09, -0.35 + i as f32 * 0.02)), "{i}");
    }
}

#[test]
fn limbs_that_meet_are_found_fused_or_not() {
    let (mut body, _) = legs(-0.03);
    let apart = body.compile().unwrap().meetings();
    let [meeting] = &apart[..] else {
        panic!("{apart:?}");
    };
    assert_eq!(
        meeting.limbs.each_ref().map(|limb| &**limb),
        ["leg_left", "leg_right"]
    );
    assert!(
        !meeting.is_fused && meeting.at.x.abs() < 0.01,
        "{meeting:?}"
    );
    body.set_fused("leg_left", "leg_right", true);
    let fused = body.compile().unwrap().meetings();
    assert!(fused.len() == 1 && fused[0].is_fused && fused[0].at == meeting.at);

    assert!(legs(0.1).0.compile().unwrap().meetings().is_empty());

    // The twin of the two legs is the same two.
    assert_eq!(body.twin_fuse(["leg_left", "leg_right"]), None);
    let twin = body.twin_fuse(["body", "leg_left"]).unwrap();
    assert_eq!(twin.each_ref().map(|limb| &**limb), ["body", "leg_right"]);

    let leg = body.find("leg_left.0").unwrap();
    assert!(body.remove(leg));
    assert!(body.fuses().is_empty());
}
