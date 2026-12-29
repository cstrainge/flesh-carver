//! A row of feathers has to open and shut with its limb, as a wing does.

use flesh_kernel::{
    Armature, Bone, Feather, Field, Joint, JointId, Pose, Quat, Quill, Scar, Vec3, mirrored,
};

fn joint(x: f32, y: f32) -> Joint {
    Joint::new(Vec3::new(x, y, 0.0), 0.04, 0.03)
}

/// A trunk along y with an arm out to either side.
fn body() -> (Armature, JointId) {
    let mut body = Armature::new("hips", joint(0.0, 0.0));
    let chest = body.grow(Armature::ROOT, "chest", joint(0.0, 0.4), Bone::default());
    let left = body.grow(chest, "arm_left", joint(0.3, 0.4), Bone::default());
    let right = body.grow(chest, "arm_right", joint(-0.3, 0.4), Bone::default());
    body.grow(left, "hand_left", joint(0.6, 0.4), Bone::default());
    body.grow(right, "hand_right", joint(-0.6, 0.4), Bone::default());
    (body, left)
}

/// Feathers under the arm, from straight down at the body to outward at the hand.
fn wing(flesh: &Field) -> Scar {
    let line: Vec<_> = (0..10)
        .map(|i| Vec3::new(0.1 + 0.05 * i as f32, 0.37, 0.0))
        .collect();
    let ends = [Vec3::new(0.0, -0.3, 0.0), Vec3::new(0.35, -0.2, 0.0)];
    let ends = ends.map(|way| Quill { way, flat: Vec3::Z });
    Scar::feathers(0.02, 0.9, 19, flesh, &line, ends).unwrap()
}

fn bent(body: &Armature, joint: JointId, by: f32) -> Field {
    let mut pose = Pose::default();
    pose.bend(joint, Quat::from_rotation_z(by));
    body.compile_posed(&pose).unwrap()
}

/// How far each feather is turned from the one before it.
fn steps(row: &[Feather]) -> Vec<f32> {
    row.windows(2)
        .map(|two| two[0].quill.way.angle_between(two[1].quill.way))
        .collect()
}

#[test]
fn a_wing_opens_and_shuts_evenly() {
    let (body, elbow) = body();
    let rest = body.compile().unwrap();
    let wing = wing(&rest);
    let open = wing.plumes(&rest);
    assert_eq!(open.len(), 19);
    assert!(open[0].quill.way.distance(Vec3::new(0.0, -0.3, 0.0)) < 1e-3);
    assert!(open[18].quill.way.distance(Vec3::new(0.35, -0.2, 0.0)) < 1e-3);
    // The hand comes back toward the body.
    let shut = wing.plumes(&bent(&body, elbow, -0.9));
    let spread = |row: &[Feather]| row[0].quill.way.angle_between(row[18].quill.way);
    assert!(
        spread(&shut) < 0.2 * spread(&open),
        "{} {}",
        spread(&shut),
        spread(&open)
    );
    for row in [&open, &shut] {
        let steps = steps(row);
        let even = spread(row) / 18.0;
        assert!(
            steps.iter().all(|step| (step - even).abs() < 2e-3),
            "{steps:?}"
        );
        for (a, b) in row.iter().zip(&open) {
            assert!((a.quill.way.length() - b.quill.way.length()).abs() < 1e-4);
            assert!(a.quill.way.normalize().dot(a.quill.flat).abs() < 1e-4);
        }
    }
}

#[test]
fn the_other_wing_is_a_mirror_image() {
    let (body, _) = body();
    let rest = body.compile().unwrap();
    let wing = wing(&rest);
    let twin = wing.twin(&body).unwrap().plumes(&rest);
    for (a, b) in wing.plumes(&rest).iter().zip(&twin) {
        assert!(mirrored(a.root).distance(b.root) < 1e-3);
        assert!(mirrored(a.quill.way).distance(b.quill.way) < 1e-3);
        assert!(mirrored(a.quill.flat).distance(b.quill.flat) < 1e-3);
    }
}

#[test]
fn feathers_stay_on_what_is_left_of_a_limb() {
    let (body, _) = body();
    let rest = body.compile().unwrap();
    let mut wing = wing(&rest);
    let before = wing.plumes(&rest);
    let mut stump = body.clone();
    stump.remove(stump.find("hand_left").unwrap());
    let stump = stump.compile().unwrap();
    wing.prune(&stump);
    let after = wing.plumes(&stump);
    assert_eq!(after.len(), 19);
    assert!(after[0].quill.way.distance(before[0].quill.way) < 1e-3);
    // The last one is where the arm ends now, and as it was there.
    let last = after[18];
    assert!(last.root.x < 0.4, "{}", last.root);
    let was = before.iter().min_by(|a, b| {
        let away = |f: &Feather| f.root.distance(last.root);
        away(a).total_cmp(&away(b))
    });
    assert!(was.unwrap().quill.way.angle_between(last.quill.way) < 0.1);
}

#[test]
fn feathers_stay_where_they_are_when_bones_are_replaced() {
    let (mut body, elbow) = body();
    let old = body.compile().unwrap();
    let wing = wing(&old);
    body.set_radius(elbow, 0.041);
    let new = body.compile().unwrap();
    let moved = wing.moved_over(&old, &new).pop().unwrap();
    for (a, b) in wing.plumes(&old).iter().zip(&moved.plumes(&new)) {
        assert!(a.root.distance(b.root) < 4e-3);
        assert!(a.quill.way.distance(b.quill.way) < 4e-3);
    }
}

#[test]
fn feathers_are_no_clay_and_come_with_their_slider() {
    let (body, _) = body();
    let rest = body.compile().unwrap();
    let mut wing = wing(&rest);
    assert!(!wing.is_clay());
    wing.set_dose(0.5);
    let half = wing.plumes(&rest);
    assert!((half[0].quill.way.length() - 0.15).abs() < 1e-3);
    wing.set_dose(-1.0);
    assert_eq!(wing.plumes(&rest), []);
}
