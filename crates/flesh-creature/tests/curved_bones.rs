//! Bones that leave the straight line between their joints.

use flesh_creature::Document;
use flesh_kernel::{Armature, Pose, Quat, TaperedCapsule, Vec3};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, path::PathBuf};

const PLAIN: &str = r#"
    bone body {
      points = [(0, 0, 0), (0, 1, 0)]
      radius = 0.1
    }
    bone arm {
      parent = body.points[1]
      points = [(0, 0, 0), (0.4, 0, 0), (0.8, 0, 0)]
      radius = 0.05
      front = (0, 0, 1)
      EXTRA
    }
"#;

fn armature(limbs: &str) -> Armature {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("curved_bones");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{}.flesh", COUNT.fetch_add(1, Ordering::Relaxed)));
    fs::write(
        &path,
        format!("creature test {{\nanatomy {{\n{limbs}\n}}\n}}"),
    )
    .unwrap();
    let body = Document::open(&path).unwrap().build();
    assert!(body.notices.is_empty(), "{:?}", body.notices);
    body.armature.unwrap()
}

fn arm(extra: &str) -> Armature {
    armature(&PLAIN.replace("EXTRA", extra))
}

fn part(armature: &Armature, pose: &Pose, name: &str) -> TaperedCapsule {
    let field = armature.compile_posed(pose).unwrap();
    field
        .parts()
        .iter()
        .find(|part| &*part.name == name)
        .unwrap()
        .posed
        .clone()
}

/// The place on a bone itself.
fn on(bone: &TaperedCapsule, t: f32) -> Vec3 {
    let [a, b] = [0.0, std::f32::consts::PI].map(|around| bone.skin_at(t, around).0);
    0.5 * (a + b)
}

#[test]
fn a_bow_moves_the_middle_and_not_the_ends() {
    let straight = part(&arm(""), &Pose::default(), "arm.1");
    let bent = part(&arm("bow = [0, 0.1, 0]"), &Pose::default(), "arm.1");
    assert!(on(&bent, 0.0).distance(on(&straight, 0.0)) < 1e-3);
    assert!(on(&bent, 1.0).distance(on(&straight, 1.0)) < 1e-3);
    let off = on(&bent, 0.5) - on(&straight, 0.5);
    assert!(off.distance(Vec3::new(0.0, 0.0, 0.04)) < 1e-3, "{off}");
    let next = |armature: &Armature| part(armature, &Pose::default(), "arm.2");
    assert!(
        next(&arm("")).distance(Vec3::ONE).value
            == next(&arm("bow = [0, 0.1, 0]")).distance(Vec3::ONE).value
    );
}

#[test]
fn a_curved_limb_goes_the_same_way_on_both_sides_of_a_joint() {
    let limbs = PLAIN
        .replace("(0.8, 0, 0)", "(0.7, 0.25, 0.1)")
        .replace("EXTRA", "curved = true");
    let armature = armature(&limbs);
    let [a, b] = ["arm.1", "arm.2"].map(|name| part(&armature, &Pose::default(), name));
    let into = (on(&a, 1.0) - on(&a, 0.98)).normalize();
    let out = (on(&b, 0.02) - on(&b, 0.0)).normalize();
    assert!(into.dot(out) > 0.998, "{into} {out}");
}

#[test]
fn the_hard_bone_stays_in_the_middle_of_the_flesh() {
    for extra in [
        "bow_side = [0, 0.1, 0]\nbow = [0, 0.2, -0.2]",
        "bow_side = [0, 0.1, 0]\nbow = [0, 0.2, -0.2]\ncurved = true",
        "bow_side = [0, 0.1, 0]\nbow = [0, 0.2, -0.2]\nsegments = 9",
        "bow = [0, 0.2, 0]\nmuscle = [1.3]",
    ] {
        let armature = arm(extra);
        let elbow = armature.find("arm.1").unwrap();
        let mut bent = Pose::default();
        bent.bend(elbow, Quat::from_rotation_z(0.6));
        for pose in [Pose::default(), bent] {
            let flesh = armature.compile_posed(&pose).unwrap();
            let bones = armature.compile_bones(&pose, &flesh);
            for bone in bones
                .parts()
                .iter()
                .filter(|part| part.name.starts_with("arm"))
            {
                for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let p = on(&bone.posed, t);
                    let depth = flesh.distance(p).value;
                    assert!(
                        depth < -0.025,
                        "{extra}: {} at {t} is {depth} deep",
                        bone.name
                    );
                }
            }
        }
    }
}

#[test]
fn what_hangs_on_a_bone_comes_along() {
    let hanging = |bows: &str| {
        armature(&format!(
            "{} bone spike {{\nparent = arm.points[0.5]\npoints = [(0, 0.05, 0), (0, 0.2, 0)]\nradius = 0.02\n}}",
            PLAIN.replace("EXTRA", bows)
        ))
    };
    let tip = |armature: &Armature| {
        armature
            .joint_at_rest(armature.find("spike.1").unwrap())
            .position
    };
    let moved = tip(&hanging("bow = [0, 0.1, 0]")) - tip(&hanging(""));
    assert!(moved.distance(Vec3::new(0.0, 0.0, 0.04)) < 1e-3, "{moved}");
}

#[test]
fn a_bend_is_never_tighter_than_the_flesh_is_thick() {
    let fat = arm("bow = [0, 0.5, 0]");
    let bone = part(&fat, &Pose::default(), "arm.1");
    assert!(bone.slope_bound() < 4.0, "{}", bone.slope_bound());
}

#[test]
fn the_distance_never_changes_faster_than_it_says() {
    let bone = part(
        &arm("bow_side = [0, 0.15, 0]\nbow = [0, 0.2, 0]"),
        &Pose::default(),
        "arm.1",
    );
    let step = 1e-3;
    let mut most = 0.0_f32;
    for i in 0..8000 {
        let f = |k: usize| ((i * k) % 997) as f32 / 997.0;
        let p = Vec3::new(f(31) * 0.7 - 0.15, 0.85 + 0.3 * f(57), f(83) * 0.4 - 0.15);
        let there = bone.distance(p).value;
        if !(-0.02..0.1).contains(&there) {
            continue;
        }
        for way in [Vec3::X, Vec3::Y, Vec3::Z] {
            let rise = (bone.distance(p + way * step).value - there).abs() / step;
            most = most.max(rise);
        }
    }
    assert!(
        most <= bone.slope_bound() * 1.02,
        "{most} {}",
        bone.slope_bound()
    );
}
