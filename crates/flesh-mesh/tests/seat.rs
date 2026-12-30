//! Hard limbs in hard bodies.

use std::collections::BTreeSet;

use flesh_kernel::{Armature, Bone, Form, Joint, Vec3};
use flesh_mesh::{Kind, Model};

#[test]
fn soft_skin_closes_the_gap_around_a_hard_limb_and_bends_with_it() {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.01);
    let mut armature = Armature::new("crab", joint(0.0, 0.0, -0.35, 0.12));
    let [mut last, mut middle] = [Armature::ROOT; 2];
    for (i, z) in [0.0, 0.35].into_iter().enumerate() {
        let at = joint(0.0, 0.0, z, 0.15);
        last = armature.grow(last, format!("shell.{i}"), at, Bone::default());
        if i == 0 {
            middle = last;
        }
    }
    let bare = Form {
        cover: 0.0,
        bulge: 0.0,
        ..Form::default()
    };
    armature.set_solid(last, 1.0, bare);
    let hip = armature.grow(
        middle,
        "leg.0",
        joint(0.12, 0.02, 0.0, 0.05),
        Bone::default(),
    );
    let knee = armature.grow(hip, "leg.1", joint(0.4, 0.05, 0.0, 0.04), Bone::default());
    armature.set_solid(knee, 1.0, Form { seat: 1.0, ..bare });
    let model = Model::new("crab", &armature, &armature.compile().unwrap()).unwrap();

    let is_seat = |piece: &&flesh_mesh::Piece| piece.name.ends_with("_seat");
    let seat = model.pieces.iter().find(is_seat).expect("soft skin");
    assert_eq!(seat.kind, Kind::Skin);
    let finest = &seat.versions[0];
    let quads = seat.versions.iter().map(|shape| shape.mesh.quads.len());
    let quads: Vec<usize> = quads.collect();
    assert!(
        quads.windows(2).all(|two| two[0] == 4 * two[1]),
        "{quads:?}"
    );
    // It lies in the shell, right under its surface, all the way around.
    for p in &finest.mesh.points {
        let out = p.truncate().length();
        assert!((0.05..0.17).contains(&out), "{p} is {out} from the middle");
    }
    let host = seat.on.as_deref().expect("a shell");
    let joints: BTreeSet<usize> = finest.weights.iter().flatten().map(|(j, _)| *j).collect();
    assert!(joints.len() > 1, "it goes along with the leg");
    for shares in &finest.weights {
        let all: f32 = shares.iter().map(|(_, share)| share).sum();
        assert!((all - 1.0).abs() < 1e-4, "{shares:?}");
    }
    // A file has it as a part of the shell.
    let joined = model.joined();
    assert!(!joined.pieces.iter().any(|piece| is_seat(&piece)));
    assert!(joined.pieces.iter().any(|piece| piece.name == host));
}
