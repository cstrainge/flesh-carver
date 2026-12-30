use flesh_kernel::{
    Armature, Bone, Bulge, Contour, Field, Joint, JointId, Part, Plate, Pose, Quat, Shaped, Strap,
    Vec2, Vec3,
};

const RADII: [f32; 3] = [0.07, 0.06, 0.04];

/// An arm along x, and a muscle from its upper half to its lower, on the side that y
/// points to if `inner`, and on the other if not.
fn strapped(inner: bool, belly: f32) -> (Armature, JointId) {
    let joint = |i: usize| Joint::new(Vec3::X * (0.4 * i as f32 - 0.4), RADII[i], 0.04);
    let mut arm = Armature::new("shoulder", joint(0));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(1), Bone::default());
    arm.grow(elbow, "wrist", joint(2), Bone::default());
    let flesh = arm.compile().unwrap();
    let side = if inner { Vec3::Y } else { Vec3::NEG_Y };
    let on = |x: f32| {
        let from = Vec3::X * x + side;
        flesh.raycast(from, -side).unwrap()
    };
    let mut strap = Strap::between("muscle1", &flesh, [on(-0.3), on(0.15)]).unwrap();
    let bulge = strap.bulge_at(0.5);
    strap.set_bulge(
        bulge,
        Bulge {
            at: 0.5,
            radius: belly,
        },
    );
    arm.add_strap(strap);
    (arm, elbow)
}

/// Positive angles close the arm toward y.
fn bent(arm: &Armature, elbow: JointId, angle: f32) -> Field {
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_z(angle));
    arm.compile_posed(&pose).unwrap()
}

fn thickest(field: &Field) -> f32 {
    let radii = field.strap("muscle1").flat_map(|part| part.posed.radii());
    radii.fold(0.0, f32::max)
}

fn length(field: &Field) -> f32 {
    field.strap("muscle1").map(|part| part.posed.length()).sum()
}

#[test]
fn a_strap_bunches_up_when_its_ends_come_closer() {
    let (arm, elbow) = strapped(true, 0.05);
    let rest = bent(&arm, elbow, 0.0);
    assert_eq!(rest.strap("muscle1").count(), 3);
    assert!((thickest(&rest) - 0.05).abs() < 1e-3);
    let closed = bent(&arm, elbow, 1.8);
    assert!(length(&closed) < 0.8 * length(&rest));
    let fuller = thickest(&closed) / thickest(&rest);
    assert!((1.06..1.25).contains(&fuller), "{fuller}");
    let opened = bent(&arm, elbow, -0.8);
    assert!(thickest(&opened) < 0.99 * thickest(&rest));
}

#[test]
fn a_toned_strap_bunches_harder() {
    let (mut arm, elbow) = strapped(true, 0.03);
    let mut closed = |tone: f32| {
        arm.strap_mut("muscle1").unwrap().tone = tone;
        thickest(&bent(&arm, elbow, 1.4))
    };
    let [soft, usual, hard] = [0.0, 0.5, 1.0].map(&mut closed);
    assert!(
        1.02 * soft < usual && 1.02 * usual < hard,
        "{soft} {usual} {hard}"
    );
}

#[test]
fn a_strap_goes_around_the_elbow_and_not_through_it() {
    let (arm, elbow) = strapped(false, 0.03);
    let rest = bent(&arm, elbow, 0.0);
    for angle in [0.5, 1.2, 1.9, 2.4] {
        let field = bent(&arm, elbow, angle);
        assert!(length(&field) > length(&rest), "{angle}");
        let bones: Vec<_> = field
            .parts()
            .iter()
            .filter(|part| !part.is_muscle)
            .collect();
        for part in field.strap("muscle1").skip(1) {
            let p = part.posed.start();
            let gaps = bones.iter().map(|bone| bone.posed.distance(p).value);
            let gap = gaps.fold(f32::INFINITY, f32::min);
            assert!((-1e-3..0.02).contains(&gap), "{angle}: {gap}");
        }
    }
}

#[test]
fn a_strap_moves_without_jumps() {
    for inner in [true, false] {
        let (arm, elbow) = strapped(inner, 0.05);
        let middles = |angle: f32| {
            let field = bent(&arm, elbow, angle);
            let ends = field.strap("muscle1").map(|part| part.posed.end());
            ends.collect::<Vec<_>>()
        };
        let mut last = middles(-2.3);
        for i in 1..=230 {
            let next = middles(-2.3 + i as f32 * 0.02);
            for (a, b) in last.iter().zip(&next) {
                assert!(a.distance(*b) < 0.02, "{inner} {i}: {}", a.distance(*b));
            }
            last = next;
        }
    }
}

#[test]
fn steps_stay_safe_beside_a_strap() {
    let (mut arm, elbow) = strapped(true, 0.07);
    for (flat, angle) in [(0.0, 0.0), (0.0, 1.9), (0.8, 1.0)] {
        arm.strap_mut("muscle1").unwrap().flat = flat;
        let field = bent(&arm, elbow, angle);
        let (center, radius) = field.bounding_sphere();
        for i in 0..6000 {
            let spread = |k: f32| ((i as f32 * k).fract() * 2.0 - 1.0) * radius;
            let p = center + Vec3::new(spread(0.618_034), spread(0.754_878), spread(0.569_84));
            let distance = field.distance(p);
            if distance.value <= 0.0 {
                continue;
            }
            for j in 0..20 {
                let y = 1.0 - 2.0 * (j as f32 + 0.5) / 20.0;
                let (sin, cos) = (j as f32 * 2.399_963).sin_cos();
                let around = (1.0 - y * y).sqrt();
                let way = Vec3::new(cos * around, y, sin * around);
                let landing = field.distance(p + way * distance.step()).value;
                assert!(landing > -1e-4, "stepped {landing} past the surface");
            }
        }
    }
}

#[test]
fn bulges_are_made_moved_and_kept_in_order() {
    let (arm, _) = strapped(true, 0.05);
    let mut strap = arm.straps()[0].clone();
    // Close to a bulge it is that one, and further away it is a new one that starts
    // out as thick as the strap was there.
    assert_eq!(strap.bulge_at(0.58), 0);
    let before = strap.profile(0.8);
    assert_eq!(strap.bulge_at(0.8), 1);
    assert_eq!(strap.bulges[1].radius, before);
    strap.set_bulge(
        1,
        Bulge {
            at: 0.2,
            radius: 0.01,
        },
    );
    assert!(strap.bulges[1].at > strap.bulges[0].at);
    let most = (0..=100).map(|i| strap.profile(i as f32 * 0.01));
    assert!(most.fold(0.0, f32::max) <= 0.05 + 1e-6);
}

#[test]
fn a_strap_goes_when_what_it_holds_on_to_goes() {
    let (mut arm, elbow) = strapped(true, 0.05);
    assert!(arm.remove(elbow));
    assert!(arm.straps().is_empty());
    arm.compile().unwrap();
}

#[test]
fn a_soft_strap_has_no_groove_and_stays_on_its_side() {
    let (mut arm, elbow) = strapped(true, 0.035);
    let bare = {
        let mut bare = arm.clone();
        bare.remove_strap("muscle1");
        bare
    };
    let mut lifts = [0.0; 2];
    for (soft, lift) in [0.0, 1.0].into_iter().zip(&mut lifts) {
        arm.strap_mut("muscle1").unwrap().soft = soft;
        for angle in [0.0, 1.8] {
            let (field, bare) = (bent(&arm, elbow, angle), bent(&bare, elbow, angle));
            // Across the upper arm, right beside the muscle and behind it.
            let height = |field: &Field, turn: f32| {
                let out = Vec3::new(0.0, turn.cos(), turn.sin());
                let from = Vec3::new(-0.08, 0.0, 0.0) + out;
                field.raycast(from, -out).unwrap().distance(from - out)
            };
            assert!((height(&field, 3.1) - height(&bare, 3.1)).abs() < 1e-4);
            if angle == 0.0 {
                *lift = height(&field, 0.75) - height(&bare, 0.75);
            }
            // Its ends fade out in the skin, and never poke through a limb.
            let (center, radius) = field.bounding_sphere();
            let (_, usual) = bare.bounding_sphere();
            assert!(radius < 1.3 * usual, "{center} {radius} {usual}");
        }
    }
    assert!(lifts[1] > lifts[0] + 0.002, "{lifts:?}");
}

#[test]
fn a_strap_from_the_body_follows_a_limb_that_glides_and_swings() {
    let joint = |y, radius| Joint::new(Vec3::Y * y, radius, 0.03);
    let mut body = Armature::new("hips", joint(0.0, 0.12));
    let waist = body.grow(Armature::ROOT, "waist", joint(0.2, 0.12), Bone::default());
    let chest = body.grow(waist, "chest", joint(0.45, 0.13), Bone::default());
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.015);
    let blade = body.sprout(
        waist,
        Some((chest, 0.7)),
        "blade",
        joint(0.06, 0.38, -0.11, 0.02),
    );
    let shoulder = joint(0.17, 0.44, -0.05, 0.03);
    let shoulder = body.grow(blade, "shoulder", shoulder, Bone::default());
    let elbow = joint(0.2, 0.15, -0.05, 0.03);
    body.grow(shoulder, "elbow", elbow, Bone::default());
    body.set_glide(blade, 0.12);

    let flesh = body.compile().unwrap();
    let on = |x: f32, y: f32| {
        let from = Vec3::new(x, y, -1.0);
        flesh.raycast(from, Vec3::Z).unwrap()
    };
    let strap = Strap::between("muscle1", &flesh, [on(0.02, 0.1), on(0.18, 0.34)]).unwrap();
    body.add_strap(strap);
    let rest = body.compile().unwrap();
    let line = |field: &Field| {
        let ends = field.strap("muscle1").map(|part| part.posed.end());
        ends.collect::<Vec<_>>()
    };
    let mut last: Option<Vec<Vec3>> = None;
    for i in 0..=60 {
        let t = i as f32 / 60.0;
        let mut pose = Pose::default();
        pose.glide(blade, Vec2::new(0.08, 0.04) * t);
        pose.bend(shoulder, Quat::from_rotation_z(2.4 * t));
        let field = body.compile_posed(&pose).unwrap();
        let line = line(&field);
        let flesh = field.parts().iter().filter(|part| !part.is_muscle);
        let flesh: Vec<_> = flesh.collect();
        for p in &line[..line.len() - 1] {
            let gaps = flesh.iter().map(|part| part.posed.distance(*p).value);
            let gap = gaps.fold(f32::INFINITY, f32::min);
            // As the blade glides off, it sinks into the hollow that opens beside the ribs.
            assert!(gap > -0.04, "{i}: {gap} into the ribs");
        }
        for (a, b) in last.iter().flatten().zip(&line) {
            assert!(a.distance(*b) < 0.04, "{i}: jumped {}", a.distance(*b));
        }
        if i == 60 {
            assert!(length(&field) > 1.2 * length(&rest));
            assert!(thickest(&field) < 0.95 * thickest(&rest));
        }
        last = Some(line);
    }
}

/// A muscle that swells beside a plate until it covers it, and where that puts the plate.
#[test]
fn a_swelling_strap_lifts_a_plate_straight_up_and_goes_over_a_buried_one() {
    for (depth, is_lifted) in [(1.5, true), (0.0, false)] {
        let (mut arm, _) = strapped(true, 0.02);
        let flesh = arm.compile().unwrap();
        let way = Quat::from_rotation_x(0.7) * Vec3::Y;
        let stroke: Vec<_> = (0..60)
            .map(|i| {
                let (sin, cos) = (i as f32 * 0.105).sin_cos();
                let at = Vec3::new(-0.1 + 0.025 * cos, 0.0, 0.0) + way.cross(Vec3::X) * 0.02 * sin;
                flesh.raycast(at + way, -way).unwrap()
            })
            .collect();
        let mut plate = Plate::drawn("plate1", &flesh, &stroke).unwrap();
        plate.depth = depth;
        assert_eq!(plate.is_buried(), !is_lifted);
        arm.add_plate(plate);
        let at = |arm: &Armature| arm.compile().unwrap().plates()[0].origin;
        let first = at(&arm);
        let mut last = first;
        for size in 0..40 {
            let radius = 0.02 + 0.005 * size as f32;
            let strap = arm.strap_mut("muscle1").unwrap();
            strap.set_bulge(0, Bulge { at: 0.5, radius });
            let now = at(&arm);
            let gone = now - first;
            let aside = gone.reject_from_normalized(way).length();
            assert!(aside < 0.004 + 0.1 * gone.length(), "{radius}: {gone}");
            assert!(now.distance(last) < 0.02, "{radius}: {}", now - last);
            last = now;
        }
        let up = (last - first).dot(way);
        assert!(
            if is_lifted {
                up > 0.05
            } else {
                up.abs() < 0.004
            },
            "{up}"
        );
    }
}

#[test]
fn a_wide_end_is_no_thicker_and_closes_when_it_swings() {
    let (mut arm, elbow) = strapped(true, 0.02);
    let end = |field: &Field| {
        let part = field.strap("muscle1").next().unwrap();
        let ([radius, _], [section, _]) = (part.posed.radii(), part.posed.sections());
        let wide = section.aspect.sqrt();
        [radius * wide, radius / wide]
    };
    let [_, thick] = end(&bent(&arm, elbow, 0.0));
    let [wide, _] = end(&bent(&arm, elbow, 0.0));
    arm.strap_mut("muscle1").unwrap().wide = [3.0, 1.0];
    let [wider, now] = end(&bent(&arm, elbow, 0.0));
    assert!((wider - 3.0 * wide).abs() < 1e-4, "{wide} {wider}");
    assert!((now - thick).abs() < 1e-4, "{thick} {now}");
    let mut pose = Pose::default();
    let turned = Quat::from_rotation_y(1.2);
    pose.bend(elbow, turned);
    let [swung, _] = end(&arm.compile_posed(&pose).unwrap());
    assert!(swung < wider && swung >= wide, "{wide} {swung} {wider}");
}

#[test]
fn a_taut_strap_stands_out_where_its_joint_bends_toward_it() {
    let (mut arm, elbow) = strapped(true, 0.006);
    let mut bare = arm.clone();
    bare.remove_strap("muscle1");
    let strap = arm.strap_mut("muscle1").unwrap();
    (strap.thickness, strap.tone, strap.soft) = (0.006, 0.0, 0.5);
    let mut heights = |taut: f32| {
        arm.strap_mut("muscle1").unwrap().taut = taut;
        [-0.6, 0.0, 0.4].map(|angle| {
            let [with, without] = [&arm, &bare].map(|arm| {
                let from = Vec3::new(-0.12, 1.0, 0.0);
                let field = bent(arm, elbow, angle);
                field.raycast(from, Vec3::NEG_Y).unwrap().y
            });
            with - without
        })
    };
    let [away, rest, toward] = heights(1.0);
    assert!(toward > rest + 0.002, "{rest} {toward}");
    assert!(away < rest - 0.001 && away > -1e-4, "{away} {rest}");
    // Never so far that there would be a gap under it.
    assert!(toward < 0.0145, "{toward}");
    let [away, rest, toward] = heights(0.0);
    assert!(
        (away - rest).abs() < 2e-3 && (toward - rest).abs() < 3e-3,
        "{away} {rest} {toward}"
    );
}

#[test]
fn a_taut_strap_stays_on_the_skin_across_limbs() {
    let joint = |x: f32, radius| Joint::new(Vec3::X * x, radius, 0.02);
    let mut arm = Armature::new("elbow", joint(-0.3, 0.045));
    let wrist = arm.grow(Armature::ROOT, "wrist", joint(0.0, 0.025), Bone::default());
    // The hand is a limb of its own.
    let hand = arm.sprout(wrist, None, "hand", joint(0.005, 0.025));
    arm.grow(hand, "knuckle", joint(0.12, 0.03), Bone::default());
    let flesh = arm.compile().unwrap();
    let on = |x: f32| flesh.raycast(Vec3::new(x, 1.0, 0.0), Vec3::NEG_Y).unwrap();
    let mut cord = Strap::between("muscle1", &flesh, [on(-0.2), on(0.1)]).unwrap();
    (cord.thickness, cord.taut, cord.tone) = (0.0035, 1.0, 0.0);
    cord.bulges[0].radius = 0.004;
    arm.add_strap(cord);
    for angle in [-1.0, -0.4, 0.0, 0.5, 1.0] {
        let mut pose = Pose::default();
        pose.bend(hand, Quat::from_rotation_z(angle));
        let field = arm.compile_posed(&pose).unwrap();
        let bare = |p: Vec3| {
            let flesh = field.parts().iter().filter(|part| !part.is_muscle);
            let gaps = flesh.map(|part| part.posed.distance(p).value);
            gaps.fold(f32::INFINITY, f32::min)
        };
        for part in field.strap("muscle1") {
            for p in [part.posed.start(), part.posed.end()] {
                assert!(bare(p) < 0.008, "{angle}: {} off the skin", bare(p));
            }
        }
    }
}

#[test]
fn a_bend_steers_a_strap_aside() {
    let (mut arm, elbow) = strapped(true, 0.02);
    let flesh = arm.compile().unwrap();
    let straight = flesh.strap("muscle1").next().unwrap().rest.end();
    let from = flesh.settle_at_rest(straight);
    let to = flesh.settle_at_rest(straight + Vec3::Z * 0.03);
    let strap = arm.strap_mut("muscle1").unwrap();
    let at = strap.bulges[0].at;
    assert_eq!(strap.add_bend(at), 0);
    assert!(strap.steer(0, &flesh, from, to) && !strap.steer(9, &flesh, from, to));
    let field = bent(&arm, elbow, 0.0);
    let now = field.strap("muscle1").next().unwrap().rest.end();
    assert!((now.z - to.z).abs() < 0.004, "{to} {now}");
    // It stays aside when the arm closes, and its ends hold on where they did.
    let closed = bent(&arm, elbow, 1.2);
    assert!(closed.strap("muscle1").next().unwrap().posed.end().z > 0.02);

    // Its thick part goes along the same way, wherever that is.
    let way = |arm: &Armature| arm.compile().unwrap().strap_line("muscle1");
    let line = way(&arm);
    let strap = arm.strap_mut("muscle1").unwrap();
    let bends = strap.bends.clone();
    let old = strap.bulges[0];
    strap.set_bulge(0, Bulge { at: 0.75, ..old });
    assert_eq!(strap.bends, bends);
    for (_, p) in way(&arm) {
        let away = line.windows(2).map(|ends| {
            let way = ends[1].1 - ends[0].1;
            let t = (p - ends[0].1).dot(way) / way.length_squared().max(1e-9);
            p.distance(ends[0].1 + way * t.clamp(0.0, 1.0))
        });
        let away = away.fold(f32::INFINITY, f32::min);
        assert!(away < 0.012, "{p} is {away} off");
    }
}

#[test]
fn a_deep_strap_only_shows_as_it_swells() {
    let (mut arm, elbow) = strapped(true, 0.02);
    let mut bare = arm.clone();
    bare.remove_strap("muscle1");
    let mut heights = |deep: f32, soft: f32| {
        let strap = arm.strap_mut("muscle1").unwrap();
        (strap.deep, strap.soft, strap.tone) = (deep, soft, 1.0);
        [0.0, 1.5].map(|angle| {
            let [with, without] = [&arm, &bare].map(|arm| {
                let from = Vec3::new(-0.15, 1.0, 0.0);
                let field = bent(arm, elbow, angle);
                field.raycast(from, Vec3::NEG_Y).unwrap().y
            });
            with - without
        })
    };
    for soft in [0.0, 0.5, 1.0] {
        let [on_top, _] = heights(0.0, soft);
        let [half, _] = heights(0.5, soft);
        let [rest, bent] = heights(1.0, soft);
        assert!(
            half < 0.75 * on_top && rest < half,
            "{on_top} {half} {rest}"
        );
        assert!(rest < 0.2 * on_top, "{on_top} {rest}");
        assert!(bent > rest + 0.0005, "{rest} {bent}");
    }
}

/// On skin with a rough drawn contour, distances are not quite right, and the ends of tendons
/// once hung in the air beside a finger.
#[test]
fn a_deep_strap_ends_inside_a_thin_rough_limb() {
    let mut worst = 0.0_f32;
    for lump in 0..24 {
        let spokes = 12;
        // Far out on some sides and close to the bone on others, as where fingers fork.
        let number = |i: usize| {
            let around = (i % spokes) as f32 * std::f32::consts::TAU / spokes as f32;
            let lopsided = 1.2 + 0.8 * (around + 0.26 * lump as f32).cos();
            lopsided * (1.0 + 0.3 * ((i + 31 * lump) as f32 * 1.7).sin())
        };
        let contour = Contour::new((0..7 * spokes).map(number).collect(), spokes).unwrap();
        let joint = |x: f32, radius: f32| Joint::new(Vec3::X * x, radius, 0.002);
        let bone = |span| Bone {
            shaped: Some(Shaped {
                contour: contour.clone(),
                span,
            }),
            ..Bone::default()
        };
        let mut finger = Armature::new("knuckle", joint(0.0, 0.009));
        let middle = finger.grow(
            Armature::ROOT,
            "middle",
            joint(0.04, 0.008),
            bone([0.0, 0.5]),
        );
        finger.grow(middle, "tip", joint(0.08, 0.007), bone([0.5, 1.0]));
        let bare = finger.compile().unwrap();
        let on = |x: f32| bare.raycast(Vec3::new(x, 0.1, 0.0), Vec3::NEG_Y).unwrap();
        let mut strap = Strap::between("tendon", &bare, [on(0.01), on(0.065)]).unwrap();
        strap.thickness = 0.0035;
        strap.bulges.clear();
        (strap.deep, strap.soft) = (1.0, 1.0);
        // As if the finger had another shape when the tendon was laid.
        for end in &mut strap.ends {
            end.offset = end.offset.normalize() * 0.009;
        }
        finger.add_strap(strap);
        let field = finger.compile().unwrap();
        // Around the finger, how much further out the skin is than without the tendon.
        for i in 0..14 * 24 {
            let x = 0.005 + 0.005 * (i / 24) as f32;
            let (sin, cos) = ((i % 24) as f32 * std::f32::consts::TAU / 24.0).sin_cos();
            let out = Vec3::new(0.0, cos, sin);
            let from = Vec3::X * x + out * 0.1;
            let hits = [&field, &bare].map(|field| field.raycast(from, -out));
            if let [Some(with), Some(without)] = hits {
                worst = worst.max((with - without).dot(out));
            }
        }
    }
    assert!(worst < 0.003, "{worst}");
}

/// A tail of seven bones with a muscle along its side, and how much air is under that at most
/// when the tail curls toward it by `angle` at every joint.
fn air_in_a_curl(free: f32, angle: f32) -> f32 {
    let joint = |i: usize| Joint::new(Vec3::X * (0.2 * i as f32), 0.08, 0.05);
    let mut tail = Armature::new("tail", joint(0));
    let mut joints = vec![Armature::ROOT];
    for i in 1..=7 {
        let name = format!("tail{i}");
        joints.push(tail.grow(joints[i - 1], name, joint(i), Bone::default()));
    }
    let bare = tail.clone();
    let flesh = tail.compile().unwrap();
    let on = |x: f32| flesh.raycast(Vec3::new(x, 1.0, 0.0), Vec3::NEG_Y).unwrap();
    let mut strap = Strap::between("muscle1", &flesh, [on(0.15), on(1.05)]).unwrap();
    strap.free = free;
    tail.add_strap(strap);
    let mut pose = Pose::default();
    for joint in &joints[1..7] {
        pose.bend(*joint, Quat::from_rotation_z(angle));
    }
    let (posed, bare) = (
        tail.compile_posed(&pose).unwrap(),
        bare.compile_posed(&pose).unwrap(),
    );
    let under = posed.strap("muscle1").flat_map(|part| {
        let piece = &part.posed;
        (0..=8).map(|i| {
            let p = piece.start().lerp(piece.end(), i as f32 / 8.0);
            // From its middle down to the skin, less what of that is its own flesh.
            bare.distance(p).value + piece.distance(p).value.min(0.0)
        })
    });
    under.fold(f32::MIN, f32::max)
}

#[test]
fn a_strap_only_leaves_the_body_on_purpose() {
    for i in 0..=12 {
        let angle = 0.06 * i as f32;
        let air = air_in_a_curl(0.0, angle);
        assert!(air < 1e-2, "{air} under it at {angle}");
    }
    let [held, half, free] = [0.0, 0.5, 1.0].map(|free| air_in_a_curl(free, 0.5));
    assert!(
        held < half && half < free && free > 0.05,
        "{held} {half} {free}"
    );
}

#[test]
fn a_strap_lies_on_steep_flesh_and_not_above_it() {
    // A limb with a sharp fin along its back and a thick end, and a muscle on its belly.
    let lying = |fin: f32| {
        let spokes = 48;
        let row = (0..spokes).map(|i| if i == spokes / 2 { fin } else { 1.0 });
        let contour = Contour::new(row.collect::<Vec<_>>().repeat(5), spokes).unwrap();
        let joint = |x: f32, radius: f32| Joint::new(Vec3::X * x, radius, 0.02);
        let bone = |span| Bone {
            shaped: Some(Shaped {
                contour: contour.clone(),
                span,
            }),
            ..Bone::default()
        };
        let mut limb = Armature::new("hip", joint(0.0, 0.05));
        let knee = limb.grow(Armature::ROOT, "knee", joint(0.4, 0.05), bone([0.0, 0.5]));
        limb.grow(knee, "foot", joint(0.8, 0.3), bone([0.5, 1.0]));
        let bare = limb.compile().unwrap();
        // The front of a contour's rows, away from the fin.
        let front = bare.parts()[1].posed.frame()[2];
        let on = |x: f32| bare.raycast(Vec3::X * x + front, -front).unwrap();
        let mut strap = Strap::between("muscle1", &bare, [on(0.15), on(0.65)]).unwrap();
        strap.thickness = 0.001;
        strap.bulges.clear();
        limb.add_strap(strap);
        let field = limb.compile().unwrap();
        let steep = |part: &Part| part.posed.distance(Vec3::ZERO).slope;
        let slope = bare.parts().iter().map(steep).fold(0.0, f32::max);
        let middle = field.strap("muscle1").next().unwrap().posed.end();
        (bare.distance(middle).value, slope)
    };
    let ((smooth, _), (steep, slope)) = (lying(1.0), lying(7.5));
    assert!(slope > 14.0, "{slope}");
    assert!(
        (steep - smooth).abs() < 0.002,
        "{steep} instead of {smooth}"
    );
}
