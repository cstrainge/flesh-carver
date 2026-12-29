//! Flesh on the floor.

use std::sync::Arc;

use flesh_kernel::*;

/// A foot, more or less: a leg down to a heel, and from there to the toes.
fn foot() -> Armature {
    let joint = |at: Vec3, radius: f32| Joint::new(at, radius, 0.03);
    let mut body = Armature::new("knee", joint(Vec3::Y * 0.5, 0.06));
    let root = body.find("knee").unwrap();
    let heel = body.grow(root, "heel", joint(Vec3::Y * 0.05, 0.045), Bone::default());
    let toes = Vec3::new(0.0, 0.035, 0.16);
    body.grow(heel, "toes", joint(toes, 0.035), Bone::default());
    body
}

fn standing(floor: Floor, soft: f32) -> (Field, Option<Press>) {
    let body = foot();
    let mut flesh = body.compile().unwrap();
    let bones = body.compile_bones(&Pose::default(), &flesh);
    let press = Press::new(&flesh, &bones, &floor, soft);
    flesh.set_press(press.clone().map(Arc::new));
    (flesh, press)
}

/// The lowest skin over a place on the floor.
fn sole(flesh: &Field, floor: &Floor, at: Vec3) -> Option<f32> {
    let from = at - floor.up() * 1.0;
    flesh.raycast(from, floor.up()).map(|p| floor.above(p))
}

/// How much of a level slice is flesh, in square meters.
fn slice(flesh: &Field, y: f32) -> f32 {
    let side = 0.002;
    let count = (0..150 * 200).filter(|i| {
        let (x, z) = ((i % 150) as f32 - 75.0, (i / 150) as f32 - 50.0);
        flesh.distance(Vec3::new(x * side, y, z * side)).value < 0.0
    });
    count.count() as f32 * side * side
}

fn volume(flesh: &Field) -> f32 {
    (0..60)
        .map(|i| slice(flesh, -0.03 + 0.0035 * i as f32) * 0.0035)
        .sum()
}

#[test]
fn a_foot_goes_flat_on_the_floor() {
    let floor = Floor::level(0.01);
    let (flesh, press) = standing(floor, 1.0);
    let press = press.expect("it touches the floor");
    println!("slope {} most {}", press.slope(), press.most());
    let mut flat = 0;
    for i in 0..60 {
        let at = Vec3::new(0.0, 0.0, -0.05 + 0.004 * i as f32);
        let Some(low) = sole(&flesh, &floor, at) else {
            continue;
        };
        println!("{:.3} {low:.4}", at.z);
        assert!(low > -0.0015, "{low} at {at}");
        flat += usize::from(low < 0.0005);
    }
    assert!(flat > 25, "{flat}");
}

#[test]
fn it_bulges_beside_and_keeps_its_volume() {
    let bare = foot().compile().unwrap();
    let floor = Floor::level(0.012);
    let (flesh, _) = standing(floor, 1.0);
    let [before, after] = [&bare, &flesh].map(|flesh| slice(flesh, 0.025));
    println!("slice {before} {after}");
    assert!(after > 1.03 * before, "{before} {after}");
    let under = (0..30).map(|i| slice(&bare, 0.012 - 0.0005 - 0.001 * i as f32) * 0.001);
    let under: f32 = under.sum();
    let [before, after] = [&bare, &flesh].map(volume);
    println!("volume {before} {after}, under {under}");
    assert!(
        (after - before).abs() < 0.5 * under,
        "{before} {after} {under}"
    );
}

#[test]
fn bone_stops_it() {
    // So deep that the bone is below the floor.
    let floor = Floor::level(0.05);
    let (flesh, press) = standing(floor, 1.0);
    let low = sole(&flesh, &floor, Vec3::Z * 0.1).unwrap();
    println!("low {low} slope {}", press.unwrap().slope());
    assert!(low < -0.01, "{low}");
}

#[test]
fn nothing_happens_above_the_floor() {
    assert!(standing(Floor::level(-0.01), 1.0).1.is_none());
}

#[test]
fn the_slope_it_tells_is_true() {
    for (height, tilt) in [(0.01, 0.0), (0.03, 0.2)] {
        let floor = Floor {
            height,
            tilt: [tilt, 0.0],
        };
        let (_, press) = standing(floor, 1.0);
        let press = press.unwrap();
        let mut most = 0.0f32;
        for i in 0..200_000u32 {
            let part = |k: u32| (i.wrapping_mul(k) % 9973) as f32 / 9973.0;
            let p = Vec3::new(
                part(7919) * 0.3 - 0.15,
                part(6101) * 0.1 - 0.02,
                part(4513) * 0.4 - 0.1,
            );
            let way = Vec3::new(part(3001) - 0.5, part(1709) - 0.5, part(881) - 0.5)
                .normalize_or(Vec3::X);
            let q = p + way * 1e-3;
            let gone = |p: Vec3| p - press.from(p);
            most = most.max((gone(q) - gone(p)).length() / 1e-3);
        }
        println!("{most} of {}", press.slope());
        assert!(
            most <= press.slope() * 1.05 + 0.01,
            "{most} {}",
            press.slope()
        );
    }
}
