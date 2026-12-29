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

#[test]
fn a_tendon_stays_in_the_hand_when_a_knuckle_is_pulled_far_out() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/arm.flesh");
    let text = std::fs::read_to_string(path).unwrap();
    let was = "(0.00030, 0.00000, -0.00147), (0.04938, 0.02021, -0.01931), \
               (0.07132, 0.02869, -0.04246), (0.08578, 0.03388, -0.06823)";
    assert!(
        text.contains(was),
        "the pinky of the sample arm has changed"
    );
    for pulled in [0.0, 0.02, 0.04, 0.055] {
        let points = [
            Vec3::new(0.0003, 0.0, -0.00147),
            Vec3::new(0.04938, 0.02021, -0.01931),
            Vec3::new(0.07132, 0.02869, -0.04246),
            Vec3::new(0.08578, 0.03388, -0.06823),
        ];
        let points = points.map(|p| {
            let p = p + Vec3::new(-0.27, -1.0, 0.0) * pulled;
            format!("({:.5}, {:.5}, {:.5})", p.x, p.y, p.z)
        });
        let file =
            std::env::temp_dir().join(format!("pulled-{}-{pulled}.flesh", std::process::id()));
        std::fs::write(&file, text.replace(was, &points.join(", "))).unwrap();
        let arm = flesh_creature::Document::open(&file)
            .unwrap()
            .build()
            .armature
            .unwrap();
        std::fs::remove_file(&file).unwrap();
        let field = arm.compile().unwrap();
        for strap in arm.straps() {
            let limbs = field
                .parts()
                .iter()
                .filter(|part| !part.name.contains("/strap/"));
            let limbs: Vec<_> = limbs.collect();
            for piece in field.strap(&strap.name) {
                for t in [0.25, 0.5, 0.75] {
                    let side = |direction| {
                        piece.posed.point(Coords {
                            t,
                            direction,
                            height: 0.0,
                        })
                    };
                    let p = side(Vec3::Z).midpoint(side(Vec3::NEG_Z));
                    let gaps = limbs.iter().map(|part| part.distance(p).value);
                    let gap = gaps.fold(f32::INFINITY, f32::min);
                    let name = &strap.name;
                    assert!(
                        gap < 0.008,
                        "{name} is {gap} off the flesh, pulled {pulled}"
                    );
                }
            }
        }
    }
}
