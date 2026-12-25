//! A scar has to stay one scar, whatever the limb under it does.

use std::{f32::consts::FRAC_PI_2, sync::Arc};

use flesh_kernel::{
    Armature, Bone, Detail, Field, Joint, JointId, Pose, Quat, Scar, ScarRelief, Vec3,
};

const WIDTH: f32 = 0.006;

/// Two 30 cm bones in a line, 45 mm thick at the elbow.
fn arm() -> (Armature, JointId) {
    let joint = |x, radius| Joint::new(Vec3::new(x, 0.0, 0.0), radius, 0.04);
    let mut arm = Armature::new("shoulder", joint(-0.3, 0.055));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.0, 0.045), Bone::default());
    arm.grow(elbow, "wrist", joint(0.3, 0.035), Bone::default());
    (arm, elbow)
}

fn bent(arm: &Armature, elbow: JointId, angle: f32) -> Field {
    arm.compile_posed(Pose::default().bend(elbow, Quat::from_rotation_z(angle)))
        .unwrap()
}

/// Paints 12 cm along the limb, centered on the elbow, on the side `out` faces.
fn paint(flesh: &Field, out: Vec3) -> Scar {
    let mut scar = Scar::new(WIDTH);
    for i in -20..=20 {
        scar.push(flesh, Vec3::X * (i as f32 * 0.003) + out * 0.046);
    }
    scar
}

fn gaps(scar: &Scar, flesh: &Field) -> Vec<f32> {
    let strand = scar.strand(flesh);
    let points = strand.points();
    points
        .windows(2)
        .map(|link| link[0].position.distance(link[1].position))
        .collect()
}

fn deepest(relief: &ScarRelief) -> f32 {
    relief
        .points()
        .iter()
        .map(|p| -relief.relief(p.position))
        .inspect(|depth| assert!(*depth > 0.0, "the scar fades out"))
        .fold(0.0, f32::max)
}

#[test]
fn a_scar_over_the_elbow_stays_whole() {
    let (arm, elbow) = arm();
    let rest = arm.compile().unwrap();
    for out in [-Vec3::Y, Vec3::Z] {
        let scar = paint(&rest, out);
        for angle in [0.0, 0.5, FRAC_PI_2, 2.2] {
            let flesh = bent(&arm, elbow, angle);
            let strand = scar.strand(&flesh);
            assert!(strand.points().len() > 20);
            for point in strand.points() {
                assert!(flesh.distance(point.position).value.abs() < 1e-4);
            }
            // Painted 3 mm apart. The outside of an elbow has to stretch.
            let widest = gaps(&scar, &flesh).into_iter().fold(0.0, f32::max);
            assert!(widest < 0.009, "{widest} apart at {angle} radians");
        }
    }
}

#[test]
fn it_can_be_painted_in_any_pose() {
    let (arm, elbow) = arm();
    let flesh = bent(&arm, elbow, FRAC_PI_2);
    let mut scar = Scar::new(WIDTH);
    let mut painted = Vec::new();
    for i in 0..20 {
        // Around the point of the elbow.
        let angle = (i as f32 * 0.07) - 1.5;
        let p = Vec3::new(angle.cos(), angle.sin(), 0.0) * 0.045;
        scar.push(&flesh, p);
        painted.push(p);
    }
    let strand = scar.strand(&flesh);
    for (point, aimed) in strand.points().iter().zip(&painted) {
        assert!(point.position.distance(*aimed) < 0.004);
    }
    let straight = arm.compile().unwrap();
    assert!(gaps(&scar, &straight).iter().all(|gap| *gap < 0.009));
}

#[test]
fn bones_that_only_touch_do_not_share_scars() {
    let joint = |x, y| Joint::new(Vec3::new(x, y, 0.0), 0.01, 0.0);
    let mut hand = Armature::new("wrist", joint(0.0, 0.0));
    let mut tips = Vec::new();
    for (name, y) in [("index", 0.0105), ("middle", -0.0105)] {
        let knuckle = hand.grow(
            Armature::ROOT,
            format!("{name}.knuckle"),
            joint(0.08, y),
            Bone::default(),
        );
        let tip = format!("{name}.tip");
        hand.grow(knuckle, tip, joint(0.18, y), Bone::default());
        tips.push(knuckle);
    }
    let rest = hand.compile().unwrap();
    let mut scar = Scar::new(0.002);
    for i in 0..8 {
        scar.push(&rest, Vec3::new(0.14 + 0.002 * i as f32, 0.002, 0.01));
    }
    let bend = Quat::from_rotation_z(-1.0);
    let moved = hand
        .compile_posed(Pose::default().bend(tips[1], bend))
        .unwrap();
    let pairs = [scar.strand(&rest), scar.strand(&moved)];
    for (a, b) in pairs[0].points().iter().zip(pairs[1].points()) {
        assert!(a.position.distance(b.position) < 1e-4);
    }
}

#[test]
fn relief_never_outruns_its_slope() {
    let (arm, elbow) = arm();
    let rest = arm.compile().unwrap();
    let mut across = Scar::new(0.009);
    for i in -12..=12 {
        across.push(&rest, Vec3::new(0.02, -0.05, i as f32 * 0.004));
    }
    let scars = [paint(&rest, -Vec3::Y), across, paint(&rest, Vec3::Y)];
    for angle in [0.0, 1.0, 2.2] {
        let flesh = bent(&arm, elbow, angle);
        let strands = scars.each_ref().map(|scar| scar.strand(&flesh));
        let relief = ScarRelief::new(&strands);
        assert!(deepest(&relief) > 0.35 * WIDTH);
        let h = 2e-4;
        let mut highest = 0.0f32;
        for point in relief.points() {
            for step in 0..60 {
                let turn = step as f32 * 0.7;
                let out = Vec3::new(turn.cos(), turn.sin(), (turn * 1.7).sin());
                let p = point.position + out * (step as f32 * 2.5e-4);
                highest = highest.max(relief.relief(p));
                let along = |e: Vec3| relief.relief(p + e * h) - relief.relief(p - e * h);
                let slope =
                    Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)).length() / (2.0 * h);
                assert!(slope <= relief.slope() * 1.01, "{slope} at {p}");
            }
        }
        assert!(highest > 0.0 && highest <= relief.max_relief());
    }
}

#[test]
fn a_ray_finds_the_scarred_surface() {
    let (arm, _) = arm();
    let mut field = arm.compile().unwrap();
    let scar = paint(&field, -Vec3::Y);
    let smooth = field.raycast(-Vec3::Y, Vec3::Y).unwrap();
    assert!((smooth.y + 0.045).abs() < 0.011);
    field.set_joint_detail(Some(Arc::new(ScarRelief::new([&scar.strand(&field)]))));
    let scarred = field.raycast(-Vec3::Y, Vec3::Y).unwrap();
    assert!(scarred.y - smooth.y > 0.25 * WIDTH);
    assert_eq!(field.raycast(-Vec3::Y, Vec3::X), None);
}
