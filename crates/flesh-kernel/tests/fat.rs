//! The same creature from skin and bones to super plump.

use flesh_kernel::{
    Armature, Bone, CrossSection, Field, Joint, JointId, Plate, Pose, Quat, Scar, Vec3,
};

/// Two 30 cm bones in a line, the second with a muscle on it and one with a shape.
fn arm(muscled: bool) -> (Armature, JointId) {
    let joint = |x, radius| Joint::new(Vec3::new(x, 0.0, 0.0), radius, 0.02);
    let mut arm = Armature::new("shoulder", joint(-0.3, 0.05));
    let shaped = Bone {
        sections: [CrossSection::ROUND, CrossSection::new(1.4, 0.5, 0.2)],
        ..Bone::default()
    };
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.0, 0.04), shaped);
    if muscled {
        let belly = arm.grow(elbow, "belly", joint(0.15, 0.05), Bone::default());
        let wrist = arm.grow(belly, "wrist", joint(0.3, 0.03), Bone::default());
        arm.add_muscle(belly, wrist, 1.0);
    } else {
        arm.grow(elbow, "wrist", joint(0.3, 0.03), Bone::default());
    }
    (arm, elbow)
}

fn with_fat(mut armature: Armature, fat: f32) -> Field {
    armature.set_fat(fat);
    armature.compile().unwrap()
}

/// How high the surface is above the bone at `x`.
fn height(flesh: &Field, x: f32) -> f32 {
    let from = Vec3::new(x, 0.0, 1.0);
    flesh.raycast(from, -Vec3::Z).expect("it is in front").z
}

#[test]
fn bony_limbs_are_knobby_and_plump_ones_bulge() {
    let at = |fat| {
        let flesh = with_fat(arm(false).0, fat);
        [-0.15, 0.0, 0.15].map(|x| height(&flesh, x))
    };
    let steps: Vec<_> = [-1.0, -0.5, 0.0, 0.5, 1.0].into_iter().map(at).collect();
    for pair in steps.windows(2) {
        assert!((0..3).all(|i| pair[0][i] < pair[1][i]), "{pair:?}");
    }
    let [bony, plump] = [steps[0], steps[4]];
    assert!(bony[2] < 0.75 * bony[1], "the bone shows at the joint");
    assert!(plump[2] > 1.05 * plump[1], "the joint is a crease");
    assert_eq!(steps[2], {
        let flesh = arm(false).0.compile().unwrap();
        [-0.15, 0.0, 0.15].map(|x| height(&flesh, x))
    });
}

#[test]
fn fat_buries_muscles() {
    // The groove beside a muscle, against the muscle itself.
    let groove = |fat| {
        let flesh = with_fat(arm(true).0, fat);
        let from = Vec3::new(0.15, 1.0, 0.0);
        let side = flesh.raycast(from, -Vec3::Y).unwrap().y;
        side / height(&flesh, 0.15)
    };
    let [bony, normal, plump] = [-1.0, 0.0, 1.0].map(groove);
    assert!(bony < normal && normal < 0.8, "{bony} {normal}");
    assert!(plump > 0.95, "{plump}");
}

#[test]
fn steps_stay_safe_at_any_weight() {
    for (muscled, fat) in [(false, -1.0), (false, 1.0), (true, -1.0), (true, 1.0)] {
        let (mut arm, elbow) = arm(muscled);
        arm.set_fat(fat);
        for angle in [0.0, 1.2, 2.5] {
            let mut pose = Pose::default();
            pose.bend(elbow, Quat::from_rotation_z(angle));
            let flesh = arm.compile_posed(&pose).unwrap();
            let (center, radius) = flesh.bounding_sphere();
            let steps = 24;
            let at = |i: usize| (i as f32 / (steps - 1) as f32 * 2.0 - 1.0) * radius;
            for i in 0..steps * steps * steps {
                let offset = Vec3::new(at(i % steps), at(i / steps % steps), at(i / steps / steps));
                let p = center + offset;
                let distance = flesh.distance(p);
                if distance.value <= 0.0 {
                    continue;
                }
                assert!(offset.length() <= radius * 1.8);
                for turn in 0..24 {
                    let turn = turn as f32 * 2.4;
                    let way = Vec3::new(turn.sin(), turn.cos(), (turn * 0.7).sin()).normalize();
                    let there = flesh.distance(p + way * distance.step() * 0.999).value;
                    assert!(there > -1e-5, "{fat} {angle} from {p} it is {there}");
                }
            }
        }
    }
}

#[test]
fn ribs_come_up_under_thin_skin_and_drown_in_fat() {
    let (mut arm, _) = arm(false);
    let flesh = arm.compile().unwrap();
    let line: Vec<Vec3> = (0..40)
        .map(|i| {
            let from = Vec3::new(-0.15, -0.03 + i as f32 * 0.0015, 1.0);
            flesh.raycast(from, -Vec3::Z).unwrap()
        })
        .collect();
    let mut rib = Plate::drawn("rib", &flesh, &line).unwrap();
    assert!(rib.is_rod);
    rib.swell = 0.0;
    rib.depth = -1.5;
    let bump = |rib: &Plate, fat| {
        let mut with = arm.clone();
        with.add_plate(rib.clone());
        let flesh = with_fat(with, fat);
        let top = flesh.raycast(Vec3::new(-0.15, 0.0, 1.0), -Vec3::Z).unwrap();
        let bare = height(&with_fat(arm.clone(), fat), -0.15);
        (top.z - bare, flesh.plate_at(top).is_some())
    };
    let [(bony, torn), (normal, _), (plump, _)] = [-1.0, 0.0, 1.0].map(|fat| bump(&rib, fat));
    assert!(bony > 1.5 * normal && normal > 0.0, "{bony} {normal}");
    assert!(!torn, "thin skin still holds");
    assert!(plump < 2e-4, "{plump}");
    // One that was pulled all the way out stays out.
    rib.depth = Plate::DEPTHS[1];
    arm.add_plate(rib);
    for fat in [-1.0, 0.0, 1.0] {
        let flesh = with_fat(arm.clone(), fat);
        let rib = &flesh.plates()[0];
        // The skin may slide a little as it swells.
        let above = rib.origin + rib.out();
        let top = flesh.raycast(above, -rib.out()).unwrap();
        assert!(flesh.plate_at(top).is_some(), "at {fat}");
    }
}

#[test]
fn fat_in_one_place_stays_there() {
    let (mut arm, elbow) = arm(false);
    let heights = |arm: &Armature| {
        let flesh = arm.compile().unwrap();
        [-0.3, -0.15, 0.0, 0.15, 0.3].map(|x| height(&flesh, x))
    };
    let before = heights(&arm);
    arm.set_fat_at(elbow, 1.0);
    let after = heights(&arm);
    for i in 1..4 {
        assert!(after[i] > 1.2 * before[i], "{before:?} {after:?}");
    }
    for i in [0, 4] {
        assert!((after[i] - before[i]).abs() < 0.1 * before[i], "{after:?}");
    }
    // It adds to that of the whole creature.
    arm.set_fat(-1.0);
    let mixed = heights(&arm);
    assert!(mixed[4] < 0.8 * before[4] && (mixed[2] - before[2]).abs() < 0.1 * before[2]);
}

#[test]
fn a_scar_stays_on_the_skin() {
    let (mut arm, _) = arm(true);
    let flesh = arm.compile().unwrap();
    let mut scar = Scar::new(0.006);
    for i in 0..80 {
        let from = Vec3::new(-0.2 + 0.005 * i as f32, 0.0, 1.0);
        scar.push(&flesh, flesh.raycast(from, -Vec3::Z).unwrap());
    }
    for fat in [-1.0, 1.0] {
        arm.set_fat(fat);
        let flesh = arm.compile().unwrap();
        let strand = scar.strand(&flesh);
        assert!(strand.points().len() > 20);
        for point in strand.points() {
            let off = flesh.distance(point.position).value.abs();
            assert!(off < 1e-3, "{fat}: {off} at {}", point.position);
        }
    }
}

#[test]
fn the_belly_of_a_muscle_shows_no_ring() {
    for fat in [-1.0, 0.0, 0.5, 1.0] {
        let flesh = with_fat(arm(true).0, fat);
        for way in [Vec3::Z, -Vec3::Z, Vec3::new(0.0, 0.6, 0.8)] {
            let heights: Vec<f32> = (0..=40)
                .map(|i| {
                    let at = Vec3::new(0.11 + 0.002 * i as f32, 0.0, 0.0);
                    // A ray stops just before the skin, sooner or later.
                    let mut p = flesh.raycast(at + way, -way).unwrap();
                    for _ in 0..12 {
                        p -= way * flesh.distance(p).value;
                    }
                    (p - at).dot(way)
                })
                .collect();
            // A ring makes the surface cave in on both sides of it. A muscle only
            // curves away from its belly.
            let bends = heights.windows(3).map(|w| w[0] - 2.0 * w[1] + w[2]);
            let hollow = bends.fold(0.0, f32::max);
            assert!(hollow < 2e-6, "{hollow} at {fat} toward {way}");
        }
    }
}
