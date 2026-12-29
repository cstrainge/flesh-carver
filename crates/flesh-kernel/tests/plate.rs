//! Plates go under the skin and come out through it, and both sides carry scars.

use std::sync::Arc;

use flesh_kernel::{
    Armature, Bone, Brush, Clay, Detail, Field, Joint, JointId, Plate, Pose, Quat, Scar,
    ScarRelief, Skin, Vec3,
};

/// Two 30 cm bones in a line.
fn arm() -> (Armature, JointId) {
    let joint = |x, radius| Joint::new(Vec3::new(x, 0.0, 0.0), radius, 0.04);
    let mut arm = Armature::new("shoulder", joint(-0.3, 0.055));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.0, 0.045), Bone::default());
    arm.grow(elbow, "wrist", joint(0.3, 0.035), Bone::default());
    (arm, elbow)
}

/// The point of the surface in front of `x`, `y`.
fn hit(flesh: &Field, x: f32, y: f32) -> Vec3 {
    let from = Vec3::new(x, y, 1.0);
    flesh.raycast(from, -Vec3::Z).expect("it is in front")
}

/// An oval in the middle of the upper arm, seen from the front.
fn oval(flesh: &Field) -> Plate {
    let stroke: Vec<Vec3> = (0..60)
        .map(|i| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            hit(flesh, -0.15 + 0.05 * cos, 0.025 * sin)
        })
        .collect();
    Plate::drawn("plate1", flesh, &stroke).unwrap()
}

fn plated(depth: f32) -> (Armature, JointId) {
    let (mut arm, elbow) = arm();
    let mut plate = oval(&arm.compile().unwrap());
    plate.depth = depth;
    arm.add_plate(plate);
    (arm, elbow)
}

#[test]
fn a_stroke_around_something_is_a_plate() {
    let flesh = arm().0.compile().unwrap();
    // Around by so many turns, and then what comes of it.
    let stroke = |turns: f32, [wide, high]: [f32; 2]| -> Vec<Vec3> {
        let points = (0..=100).filter_map(|i| {
            let (sin, cos) = (i as f32 * 0.01 * turns * std::f32::consts::TAU).sin_cos();
            flesh.raycast(Vec3::new(-0.15 + wide * cos, high * sin, 1.0), -Vec3::Z)
        });
        points.collect()
    };
    let is_rod = |stroke: &[Vec3]| Plate::drawn("new", &flesh, stroke).unwrap().is_rod;
    let size = [0.06, 0.035];
    for turns in [0.5, 0.7, 0.9, 1.0, 1.15] {
        assert!(!is_rod(&stroke(turns, size)), "{turns} turns");
    }
    // What overshoots is no part of it.
    let (once, more) = (stroke(1.0, size), stroke(1.15, size));
    let long = |edge: &[Vec3]| -> f32 { edge.windows(2).map(|s| s[0].distance(s[1])).sum() };
    let [once, more] = [&once, &more].map(|s| long(Plate::edge(&flesh, s).unwrap()));
    assert!((more / once - 1.0).abs() < 0.05, "{more} for {once}");
    // One that runs off the side of the body and comes back.
    let cut = stroke(1.0, [0.06, 0.2]);
    assert!(cut.len() < 90 && !is_rod(&cut));
    let ended_outside = stroke(0.72, [0.06, 0.2]);
    assert!(ended_outside.len() < 65 && !is_rod(&ended_outside));

    assert!(is_rod(&stroke(1.0, [0.08, 0.001])), "there and back");
    // Across the round side of the limb, and a little bent.
    let across = (-30..=30).filter_map(|i| {
        let y = i as f32 * 0.002;
        flesh.raycast(Vec3::new(-0.15 + 3.0 * y * y, y, 1.0), -Vec3::Z)
    });
    assert!(is_rod(&across.collect::<Vec<_>>()));
    // A rib may go around if that is what was asked for.
    assert!(
        Plate::rod("new", &flesh, &stroke(0.7, size))
            .unwrap()
            .is_rod
    );
}

#[test]
fn a_loop_is_a_plate_and_a_line_is_a_rod() {
    let flesh = arm().0.compile().unwrap();
    let plate = oval(&flesh);
    assert!(!plate.is_rod);
    assert_eq!(&*plate.home, "elbow");
    let line: Vec<Vec3> = (0..40)
        .map(|i| hit(&flesh, 0.1 + i as f32 * 0.002, 0.0))
        .collect();
    let rod = Plate::drawn("rod1", &flesh, &line).unwrap();
    assert!(rod.is_rod);
    assert_eq!(&*rod.home, "wrist");
    assert_eq!(Plate::drawn("dot", &flesh, &line[..3]), None);
}

#[test]
fn it_shows_when_it_is_out_and_bulges_when_it_is_under() {
    let bare = hit(&arm().0.compile().unwrap(), -0.15, 0.0).z;
    let mut last = f32::INFINITY;
    for (depth, shows) in [(1.5, true), (1.0, true), (-0.3, false), (-1.3, false)] {
        let flesh = plated(depth).0.compile().unwrap();
        let top = hit(&flesh, -0.15, 0.0);
        assert_eq!(flesh.plate_at(top).is_some(), shows, "at depth {depth}");
        assert!(top.z < last, "deeper is lower");
        assert!(top.z > bare + 5e-4, "it still lifts the skin at {depth}");
        last = top.z;
    }
    let deepest = plated(Plate::DEPTHS[0]).0.compile().unwrap();
    assert!((hit(&deepest, -0.15, 0.0).z - bare).abs() < 5e-4);
}

#[test]
fn a_step_never_crosses_the_surface() {
    let torn = [(1.5, 0.0), (0.8, 2.0), (0.0, 0.0), (-1.0, 4.0)].map(|case| (case, false));
    let stretched = [(1.5, 0.0), (4.0, 2.0), (6.0, 0.0)].map(|case| (case, true));
    for ((depth, swell), stretches) in torn.into_iter().chain(stretched) {
        let mut arm = plated(depth).0;
        arm.plate_mut("plate1").unwrap().swell = swell;
        arm.plate_mut("plate1").unwrap().stretches = stretches;
        let flesh = arm.compile().unwrap();
        let bound = flesh.slope_bound();
        let mut steepest = 0.0f32;
        for i in 0..40_000u32 {
            let f = |k: u32| ((i.wrapping_mul(k) >> 8) % 10_007) as f32 / 10_007.0 - 0.5;
            let p = Vec3::new(
                -0.15 + 0.16 * f(2_654_435_761),
                0.12 * f(805_459_861),
                0.045 + 0.05 * f(3_266_489_917),
            );
            let way = Vec3::new(f(668_265_263), f(374_761_393), f(2_246_822_519));
            let q = p + way.normalize_or(Vec3::X) * 2e-4;
            let change = flesh.distance(p).value - flesh.distance(q).value;
            steepest = steepest.max(change.abs() / p.distance(q));
        }
        assert!(
            steepest <= bound,
            "{steepest} beats {bound} at depth {depth}"
        );
    }
}

#[test]
fn it_moves_with_its_bone_and_with_a_limb_that_gets_thicker() {
    let (arm, _) = plated(1.5);
    let (rest, plate) = (arm.compile().unwrap(), &arm.plates()[0]);
    assert_eq!(&*plate.home, "elbow");
    let turn = Quat::from_rotation_y(0.7);
    let flesh = arm
        .compile_posed(Pose::default().bend(Armature::ROOT, turn))
        .unwrap();
    let pivot = Vec3::new(-0.3, 0.0, 0.0);
    let there = pivot + turn * (rest.plates()[0].origin - pivot);
    assert!(there.distance(flesh.plates()[0].origin) < 1e-4);

    let (mut thick, elbow) = plated(1.5);
    let above = |arm: &Armature| {
        let mut bald = arm.clone();
        bald.remove_plate("plate1");
        let [with, without] = [arm, &bald].map(|a| hit(&a.compile().unwrap(), -0.15, 0.0).z);
        with - without
    };
    let before = above(&thick);
    thick.set_radius(Armature::ROOT, 0.08);
    thick.set_radius(elbow, 0.07);
    assert!((above(&thick) - before).abs() < 2e-3);
}

/// Paints straight across the plate, as a new scar wherever the old one stops.
fn paint(flesh: &Field) -> Vec<Scar> {
    let mut scars = vec![Scar::new(0.004)];
    for i in 0..=70 {
        let p = hit(flesh, -0.22 + i as f32 * 0.002, 0.0);
        if !scars.last_mut().unwrap().push(flesh, p) {
            let mut next = Scar::new(0.004);
            next.push(flesh, p);
            scars.push(next);
        }
    }
    scars
}

#[test]
fn a_scar_in_the_skin_stays_while_the_plate_goes_under_it() {
    let (mut arm, _) = plated(-0.6);
    let scars = paint(&arm.compile().unwrap());
    assert_eq!(scars.len(), 1);
    for depth in [-0.6, -1.3, -3.0] {
        arm.plate_mut("plate1").unwrap().depth = depth;
        // Slides it along the arm too.
        arm.plate_mut("plate1").unwrap().along += 0.05;
        let flesh = arm.compile().unwrap();
        let strand = scars[0].strand(&flesh);
        assert!(!strand.on_plate());
        for (i, link) in strand.points().windows(2).enumerate() {
            let [a, b] = [link[0].position, link[1].position];
            assert!(a.distance(b) < 0.0045, "{} at {i}", a.distance(b));
            assert!(flesh.distance(a).value.abs() < 1e-4, "off the skin at {i}");
        }
        let first = strand.points()[0].position;
        assert!((first.x + 0.22).abs() < 2e-3, "it slid along to {first}");
    }
}

#[test]
fn a_gouge_rides_the_plate() {
    let (mut arm, _) = plated(1.5);
    let flesh = arm.compile().unwrap();
    let scars = paint(&flesh);
    assert_eq!(scars.len(), 3, "skin, plate, skin");
    let gouge = &scars[1];
    let strand = gouge.strand(&flesh);
    assert!(strand.on_plate());
    let relief = ScarRelief::new([&strand]);
    let middle = strand.points()[strand.points().len() / 2].position;
    assert_eq!(relief.relief(middle), 0.0);
    assert!(relief.plate_relief(middle) < -5e-4);

    let from = flesh.plates()[0].inside(middle);
    arm.plate_mut("plate1").unwrap().depth = 0.9;
    let turned = Quat::from_rotation_z(0.6);
    let flesh = arm
        .compile_posed(Pose::default().bend(Armature::ROOT, turned))
        .unwrap();
    let strand = gouge.strand(&flesh);
    let middle = strand.points()[strand.points().len() / 2].position;
    assert!(flesh.plates()[0].inside(middle).distance(from) < 1e-4);

    let mut gouge = gouge.clone();
    arm.remove_plate("plate1");
    gouge.prune(&arm.compile().unwrap());
    assert!(!gouge.is_visible());
}

#[test]
fn a_ball_keeps_its_plate_when_a_limb_grows_from_it() {
    let mut ball = Armature::new("body", Joint::new(Vec3::ZERO, 0.1, 0.03));
    let flesh = ball.compile().unwrap();
    let stroke: Vec<Vec3> = (0..60)
        .map(|i| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            hit(&flesh, 0.04 * cos, 0.04 * sin)
        })
        .collect();
    ball.add_plate(Plate::drawn("plate1", &flesh, &stroke).unwrap());
    let before = ball.compile().unwrap().plates()[0].origin;
    let end = Joint::new(Vec3::new(0.3, 0.0, 0.0), 0.05, 0.02);
    let limb = ball.grow(Armature::ROOT, "limb", end, Bone::default());
    let after = ball.compile().unwrap().plates()[0].origin;
    assert!(before.distance(after) < 5e-3, "{before} to {after}");
    ball.remove(limb);
    assert_eq!(ball.plates().len(), 1);
}

#[test]
fn a_buried_plate_inflates_the_skin_with_its_scars() {
    let (mut arm, _) = plated(-0.6);
    let scars = paint(&arm.compile().unwrap());
    let mut last = 0.0;
    for swell in [0.0, 1.0, 2.5, Plate::FULLEST] {
        arm.plate_mut("plate1").unwrap().swell = swell;
        let flesh = arm.compile().unwrap();
        let top = hit(&flesh, -0.15, 0.0);
        assert!(flesh.plate_at(top).is_none(), "the skin stays whole");
        assert!(top.z > last + 1e-3, "{} after {last}", top.z);
        last = top.z;
        let strand = scars[0].strand(&flesh);
        for link in strand.points().windows(2) {
            let [a, b] = [link[0].position, link[1].position];
            assert!(a.distance(b) < 0.007, "{}", a.distance(b));
            assert!(flesh.distance(a).value.abs() < 1e-4, "off the skin");
        }
    }
    // A bare one has no skin to inflate.
    let bare = |swell| {
        let mut arm = plated(1.5).0;
        arm.plate_mut("plate1").unwrap().swell = swell;
        hit(&arm.compile().unwrap(), -0.15, 0.0)
    };
    assert_eq!(bare(0.0), bare(4.0));
}

#[test]
fn skin_that_stretches_never_lets_the_plate_out() {
    let (mut arm, _) = plated(-1.0);
    let bare = arm.compile().unwrap();
    let scars = paint(&bare);
    let [_, highest] = {
        let plate = arm.plate_mut("plate1").unwrap();
        plate.stretches = true;
        plate.depths()
    };
    let mut last = hit(&bare, -0.15, 0.0).z;
    for depth in [0.0, 1.5, 3.0, highest] {
        arm.plate_mut("plate1").unwrap().depth = depth;
        let thick = arm.plate_mut("plate1").unwrap().thickness;
        let flesh = arm.compile().unwrap();
        let top = hit(&flesh, -0.15, 0.0).z;
        assert!(
            top > last + 0.5 * thick,
            "{depth} lifts it to {top} from {last}"
        );
        last = top;
        for i in 0..3000 {
            let (sin, cos) = (i as f32 * 2.4).sin_cos();
            let r = (i as f32 / 3000.0).sqrt();
            let from = Vec3::new(-0.15 + 0.1 * r * cos, 0.07 * r * sin, 0.0);
            // From above, and from the side to see whether it floats.
            for from in [from + Vec3::Z, from.with_z(0.02 + 0.08 * r) + Vec3::Y] {
                let way = if from.y > 0.5 { -Vec3::Y } else { -Vec3::Z };
                if let Some(p) = flesh.raycast(from, way) {
                    assert!(flesh.plate_at(p).is_none(), "it is bare at {p}, {depth}");
                }
            }
        }
        // Down the middle there is no gap between the plate and the body.
        for i in 0..100 {
            let z = top - 1e-3 - (top - 0.02) * i as f32 / 100.0;
            let inside = flesh.distance(Vec3::new(-0.15, 0.0, z)).value;
            assert!(inside < 0.0, "hollow at {z} of {top}, {depth}");
        }
        let strand = scars[0].strand(&flesh);
        assert!(!strand.on_plate());
        for link in strand.points().windows(2) {
            let [a, b] = [link[0].position, link[1].position];
            assert!(a.distance(b) < 0.012, "{} at {depth}", a.distance(b));
            assert!(flesh.distance(a).value.abs() < 2e-4, "off the skin");
        }
    }
}

/// How far a plate drawn around `x` in front stands off the skin at most, and how deep it
/// is in it, with the elbow bent.
fn off_the_skin(x: f32, angle: f32) -> [f32; 2] {
    let (mut arm, elbow) = arm();
    let flesh = arm.compile().unwrap();
    let stroke: Vec<Vec3> = (0..60)
        .map(|i| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            hit(&flesh, x + 0.06 * cos, 0.025 * sin)
        })
        .collect();
    let mut plate = Plate::drawn("plate1", &flesh, &stroke).unwrap();
    plate.depth = 1.0;
    arm.add_plate(plate);
    let mut pose = Pose::default();
    // Away from the front, so that the plate is on the outside.
    pose.bend(elbow, Quat::from_rotation_y(angle));
    let flesh = arm.compile_posed(&pose).unwrap();
    let body = flesh.bare();
    let plate = &flesh.plates()[0];
    let away = plate
        .path
        .iter()
        .map(|p| body.distance(plate.outside(*p)).value);
    away.fold([f32::NEG_INFINITY, f32::INFINITY], |[high, low], d| {
        [high.max(d), low.min(d)]
    })
}

#[test]
fn a_plate_over_a_joint_turns_like_a_kneecap() {
    // Stuck to one bone, it stood off by 3 cm on the outside of the bend and was 3.8 cm deep
    // on the inside.
    for x in [-0.05, -0.02, -0.001, 0.001, 0.02, 0.05] {
        for angle in [0.8, -0.8] {
            let [high, low] = off_the_skin(x, angle);
            assert!(high < 0.021 && low > -0.021, "{x} {angle}: {high} {low}");
        }
    }
    // It does not jump when it is drawn on the other bone.
    let sides = [-0.001, 0.001].map(|x| off_the_skin(x, 0.8));
    assert!((sides[0][0] - sides[1][0]).abs() < 2e-3, "{sides:?}");
}

/// An oval in front of the arm, that rides as told.
fn cap(flesh: &Field, x: f32, ride: Option<f32>) -> Plate {
    let stroke: Vec<Vec3> = (0..60)
        .map(|i| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            hit(flesh, x + 0.03 * cos, 0.02 * sin)
        })
        .collect();
    let mut plate = Plate::drawn("cap", flesh, &stroke).unwrap();
    plate.depth = 1.0;
    plate.ride = ride;
    plate
}

#[test]
fn a_riding_plate_sits_over_the_middle_of_a_deep_bend() {
    let (bare, elbow) = arm();
    let flesh = bare.compile().unwrap();
    let facing = |field: &Field| {
        let plate = &field.plates()[0];
        let at = |p: Vec3| plate.outside(p);
        let middle = plate.path.iter().map(|p| at(*p)).sum::<Vec3>() / plate.path.len() as f32;
        (middle, (at(Vec3::Z) - at(Vec3::ZERO)).normalize())
    };
    // On either side of the joint.
    for x in [-0.025, -0.01, 0.01, 0.025] {
        let mut arm = bare.clone();
        arm.add_plate(cap(&flesh, x, Some(0.5)));
        let (_, still) = facing(&arm.compile().unwrap());
        for angle in [0.6, 1.2, 2.2] {
            let mut pose = Pose::default();
            pose.bend(elbow, Quat::from_rotation_y(angle));
            let posed = arm.compile_posed(&pose).unwrap();
            let (middle, way) = facing(&posed);
            let half = Quat::from_rotation_y(0.5 * angle);
            assert!(
                way.angle_between(half * still) < 0.12,
                "{x} {angle}: {way} {still}"
            );
            // As it bends, it slides to the middle of the outside.
            if angle > 1.2 {
                let off = middle.normalize().angle_between(half * Vec3::Z);
                assert!(off < 0.1, "{x} {angle}: {off}");
                let away = posed.bare().distance(middle).value;
                assert!(away.abs() < 0.02, "{x} {angle}: {away}");
            }
        }
    }
}

#[test]
fn a_riding_plate_goes_as_far_as_it_is_told_and_sinks() {
    let (bare, elbow) = arm();
    let flesh = bare.compile().unwrap();
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_y(1.2));
    let posed = |ride, sink| {
        let mut arm = bare.clone();
        let mut plate = cap(&flesh, -0.02, Some(ride));
        plate.sink = sink;
        arm.add_plate(plate);
        arm.compile_posed(&pose).unwrap().plates()[0].clone()
    };
    let way = |ride| {
        let plate = posed(ride, 0.0);
        (plate.outside(Vec3::Z) - plate.outside(Vec3::ZERO)).normalize()
    };
    let [first, last] = [way(0.0), way(1.0)];
    assert!((first.angle_between(last) - 1.2).abs() < 0.02);
    let deep = |sink| posed(0.5, sink).outside(Vec3::ZERO).length();
    assert!(deep(1.0) < deep(0.0) - 1e-3 && deep(-1.0) > deep(0.0) + 1e-3);
}

#[test]
fn only_a_plate_over_a_joint_can_ride() {
    let arm = arm().0;
    let flesh = arm.compile().unwrap();
    let can_ride = |x| arm.can_ride(&flesh, &cap(&flesh, x, None));
    assert!(can_ride(-0.02) && can_ride(0.02));
    // In the middle of a bone, and at the end of the arm.
    assert!(!can_ride(-0.15) && !can_ride(0.28));
}

#[test]
fn a_plate_rides_on_flesh_that_wobbles() {
    let (arm, _) = plated(0.0);
    let mut skin = Skin::new(&arm, 1.0).unwrap();
    skin.advance(&arm.compile().unwrap(), 1.0 / 60.0);
    let mut pose = Pose::default();
    pose.shift(Vec3::Y * 0.04);
    let mut flesh = arm.compile_posed(&pose).unwrap();
    let still = flesh.plates()[0].clone();
    // How far the skin that the bones have there is from the plate's middle.
    for _ in 0..3 {
        skin.advance(&flesh, 1.0 / 60.0);
    }
    let drift = Arc::new(skin.drift().expect("it wobbles"));
    flesh.set_drift(Some(drift.clone()));
    let there = &flesh.plates()[0];
    let gone = there.origin - still.origin;
    assert!(gone.length() > 0.003, "{gone}");
    assert!((there.origin - drift.carried(still.origin)).length() < 1e-5);
    assert!((there.center - still.center - gone).length() < 1e-5);
    // Again is no further, and without the wobble it is back.
    flesh.set_drift(Some(drift));
    assert!((flesh.plates()[0].origin - still.origin - gone).length() < 1e-5);
    flesh.set_drift(None);
    assert!((flesh.plates()[0].origin - still.origin).length() < 1e-6);
}

/// A brush that is much wider than the plate would fill all of the ball around it with clay as
/// fine as the plate, and then start again on a coarser grid because it is too much.
#[test]
fn a_brush_much_wider_than_a_plate_takes_little_clay() {
    let (arm, _) = plated(1.5);
    let flesh = arm.compile().unwrap();
    let plate = &flesh.plates()[0];
    let bare = Clay::on_plate(plate);
    let dab = |brush, width, x: f32| {
        let mut scar = Scar::sculpting(brush, width, 0.5);
        scar.extend(bare.bind(plate.inside(hit(&flesh, -0.15 + x, 0.0))));
        vec![scar]
    };
    let narrow = dab(Brush::Clay, 0.2 * plate.radius, 0.01);
    let wide = dab(Brush::Inflate, 4.0 * plate.radius, 0.0);
    let mut live = bare.clone();
    live.add(&narrow);
    assert_eq!(live.voxel(), bare.voxel());
    live.begin();
    live.sculpt(&wide[0], 0..1);
    live.finish(&wide);
    assert!(live.pages().len() < 12_000, "{}", live.pages().len());

    let strokes = [narrow, wide];
    let mut again = bare.clone();
    again.follow(&flesh, &strokes);
    assert_eq!(live.voxel(), again.voxel());
    assert!(live.holds(&strokes) && again.holds(&strokes));
    let at = |clay: &Clay| {
        let mut flesh = flesh.clone();
        flesh.set_shells(&[Arc::new(clay.clone())]);
        [-0.03, -0.01, 0.0, 0.02].map(|x| hit(&flesh, -0.15 + x, 0.005))
    };
    assert_eq!(at(&live), at(&again));
    let rose = at(&live)[2].z - at(&bare)[2].z;
    assert!(rose > 0.05 * plate.radius, "{rose}");
}
