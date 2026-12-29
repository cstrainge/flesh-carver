use std::sync::Arc;

use flesh_kernel::{
    Armature, Bone, Brush, Clay, Coat, Field, Joint, JointId, Mask, Pose, Quat, Scar, Stiff, Vec3,
};

const R: f32 = 0.06;
/// Where the middles of the scutes are along the arm, on both sides of the elbow at 0.
const SCUTES: [f32; 5] = [-0.08, -0.04, 0.0, 0.04, 0.08];

/// An arm along x that bends down in the middle.
fn arm() -> (Armature, JointId) {
    let joint = |x: f32| Joint::new(Vec3::X * x, R, 0.02);
    let mut armature = Armature::new("root", joint(-0.4));
    let elbow = armature.grow(Armature::ROOT, "elbow", joint(0.0), Bone::default());
    armature.grow(elbow, "hand", joint(0.4), Bone::default());
    (armature, elbow)
}

fn top(field: &Field, x: f32, z: f32) -> Vec3 {
    let hit = field.raycast(Vec3::new(x, 1.0, z), -Vec3::Y);
    hit.expect("the arm is below")
}

/// Clay in a row of scutes along the top of the arm, and which of it is solid.
fn scutes(rest: &Field) -> (Clay, Stiff) {
    let mut clay = Clay::new(rest.clone());
    let mut mask = Mask::new("solid".into(), rest);
    let mut paint = Vec::new();
    for x in SCUTES {
        let mut lump = Scar::sculpting(Brush::Inflate, 0.02, 0.6);
        let mut dab = Scar::painting("solid".into(), 0.018, 1.0);
        for i in 0..5 {
            let p = top(rest, x, 0.001 * i as f32);
            lump.extend(clay.bind(p));
            dab.extend(clay.bind(p));
        }
        clay.add(&[lump]);
        paint.push(vec![dab]);
    }
    mask.follow(rest, &paint);
    // Nobody wants to paint all of it again for every pose.
    let over = Mask::over(&clay, None, mask.name(), &paint).unwrap();
    assert!(over.is_over(&clay, &paint) && !over.is_blank());
    let stiff = Stiff::new(&mask, clay.high()).expect("some is solid");
    (clay, stiff)
}

fn bent(armature: &Armature, elbow: JointId, angle: f32) -> Field {
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_z(angle));
    armature.compile_posed(&pose).unwrap()
}

/// How far two places on the skin of the first scute, one on either side of its middle, are
/// apart on the mold, for how far they are apart now.
fn stretch(coat: &Coat, middle: Vec3, along: Vec3) -> f32 {
    let half = 0.007;
    let [a, b] = [-half, half].map(|x| coat.to_mold(middle + along * x, 0.0).unwrap());
    a.distance(b) / (2.0 * half)
}

#[test]
fn each_patch_of_paint_is_one_piece() {
    let (armature, _) = arm();
    let (_, stiff) = scutes(&armature.compile().unwrap());
    let mut middles: Vec<f32> = stiff.patches().iter().map(|patch| patch.center.x).collect();
    middles.sort_by(f32::total_cmp);
    assert_eq!(middles.len(), SCUTES.len(), "{middles:?}");
    for (found, meant) in middles.iter().zip(SCUTES) {
        assert!((found - meant).abs() < 0.006, "{found} for {meant}");
    }
}

#[test]
fn solid_clay_keeps_its_shape_where_soft_clay_is_stretched() {
    let (armature, elbow) = arm();
    let (clay, stiff) = scutes(&armature.compile().unwrap());
    let clay = Arc::new(clay);
    let mut soft = bent(&armature, elbow, -1.0);
    let mut hard = soft.clone();
    hard.set_stiff(Some(Arc::new(stiff)));
    soft.set_clay(Some(clay.clone()));
    hard.set_clay(Some(clay));
    let [soft, coat] = [&soft, &hard].map(|field| field.coat().unwrap());
    let (stiff, held) = coat.stiff().unwrap();
    let mut worst: f32 = 0.0;
    for (patch, now) in stiff.patches().iter().zip(held) {
        let along = now.turn * Vec3::X;
        let kept = stretch(coat, now.center, along);
        assert!((kept - 1.0).abs() < 0.05, "{kept} at {}", patch.center);
        worst = worst.max((stretch(soft, now.center, along) - 1.0).abs());
        // It is still on the skin, and its middle is where it was.
        assert!(hard.bare_skin(now.center).abs() < 1e-3);
        let middle = coat.to_mold(now.center, 0.0).unwrap();
        assert!(middle.distance(patch.center) < 1e-3);
    }
    assert!(
        worst > 0.15,
        "soft clay should stretch, but only by {worst}"
    );
}

#[test]
fn clay_goes_over_from_solid_to_soft_without_a_jump() {
    let (armature, elbow) = arm();
    let (clay, stiff) = scutes(&armature.compile().unwrap());
    let mut field = bent(&armature, elbow, -0.5);
    field.set_stiff(Some(Arc::new(stiff)));
    field.set_clay(Some(Arc::new(clay)));
    let coat = field.coat().unwrap();
    let step = 0.0005;
    let mut last: Option<Vec3> = None;
    for i in 0..400 {
        let x = -0.1 + i as f32 * step;
        let p = top(&field, x, 0.004);
        let q = coat.to_mold(p, field.bare_skin(p)).unwrap();
        if let Some(last) = last {
            assert!(
                q.distance(last) < 0.004,
                "a jump of {} at {x}",
                q.distance(last)
            );
        }
        // Clay that goes back shows twice, as a ledge.
        assert!(last.is_none_or(|last| q.x > last.x), "folded over at {x}");
        last = Some(q);
    }
    // No ray may step through it.
    for i in 0..3000 {
        let spin = |n: f32| (i as f32 * n).fract() - 0.5;
        let p = top(&field, spin(0.618) * 0.2, spin(0.755) * 0.06) + Vec3::Y * 0.004 * spin(0.33);
        let way = Vec3::new(spin(0.71), spin(0.91), spin(0.57)).normalize_or(Vec3::X) * 2e-4;
        let [a, b] = [p, p + way].map(|p| field.distance(p));
        let change = (a.value - b.value).abs() / 2e-4;
        assert!(change < 1.3 * a.slope, "{change} at {p}, told {}", a.slope);
    }
}

#[test]
fn at_rest_nothing_is_different() {
    let (armature, _) = arm();
    let mut rest = armature.compile().unwrap();
    let (clay, stiff) = scutes(&rest);
    rest.set_stiff(Some(Arc::new(stiff)));
    rest.set_clay(Some(Arc::new(clay)));
    let p = top(&rest, 0.04, 0.0);
    assert_eq!(rest.coat().unwrap().to_mold(p, 0.0), Some(p));
}

#[test]
fn a_wide_patch_is_solid_in_the_middle_too() {
    let (armature, _) = arm();
    let rest = armature.compile().unwrap();
    let clay = Clay::new(rest.clone());
    let mut dab = Scar::painting("solid".into(), 0.09, 1.0);
    for x in -10..=10 {
        dab.extend(clay.bind(top(&rest, -0.2 + 0.006 * x as f32, 0.0)));
    }
    let mut mask = Mask::new("solid".into(), &rest);
    mask.follow(&rest, &[vec![dab]]);
    let stiff = Stiff::new(&mask, 0.0).expect("some is solid");
    assert_eq!(stiff.patches().len(), 1);
    for x in -10..=10 {
        let p = top(&rest, -0.2 + 0.006 * x as f32, 0.0);
        let solid = stiff.patches()[0].at(p);
        assert!(solid > 0.99, "{solid} at {x}");
    }
}
