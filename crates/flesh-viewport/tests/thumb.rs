//! Muscles as dense and as curved as on a hand.

use flesh_kernel::{Coords, Field, Strap, Vec3};

fn out_at(field: &Field, p: Vec3) -> Vec3 {
    let rise = |e: Vec3| field.distance(p + 2e-5 * e).value - field.distance(p - 2e-5 * e).value;
    Vec3::new(rise(Vec3::X), rise(Vec3::Y), rise(Vec3::Z)).normalize()
}

#[test]
fn a_muscle_lies_on_a_thumb_without_a_crease_across_it() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/arm.flesh");
    let sample = flesh_creature::Document::open(path.as_ref()).unwrap();
    let mut arm = sample.build().armature.unwrap();
    let flesh = arm.compile().unwrap();
    let ends = [
        Vec3::new(0.2639, 0.2077, 0.0612),
        Vec3::new(0.2813, 0.3024, 0.0351),
    ];
    let mut strap = Strap::between("pad", &flesh, ends).unwrap();
    strap.flat = 0.3;
    strap.thickness *= 1.2;
    strap.bulges[0].radius *= 1.9;
    arm.add_strap(strap);
    for soft in [0.6, 1.0] {
        for at in [0.3, 0.35, 0.4, 0.45, 0.5, 0.6, 0.7] {
            let pad = arm.strap_mut("pad").unwrap();
            (pad.soft, pad.bulges[0].at) = (soft, at);
            let field = arm.compile().unwrap();
            let mut normals = Vec::new();
            for piece in field.strap("pad") {
                let steps = (piece.posed.length() / 4e-4) as usize;
                normals.extend((0..steps).map(|i| {
                    let t = i as f32 / steps as f32;
                    let top = |height| Coords {
                        t,
                        direction: Vec3::Z,
                        height,
                    };
                    let [low, high] = [0.0, 0.03].map(|height| piece.posed.point(top(height)));
                    let down = (low - high).normalize();
                    let on = field.raycast(high, down).unwrap_or(low);
                    (t, out_at(&field, on))
                }));
            }
            // Its ends are in the crook of the thumb and the hand.
            let count = normals.len();
            let middle = &normals[count / 4..3 * count / 4];
            let turns = middle
                .windows(2)
                .map(|pair| pair[0].1.angle_between(pair[1].1));
            let most = turns.fold(0.0, f32::max).to_degrees();
            assert!(
                most < 5.0,
                "{most} degrees with the bulge at {at}, soft {soft}"
            );
        }
    }
}
