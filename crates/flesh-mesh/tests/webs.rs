use flesh_kernel::{Armature, Bone, Joint, Root, Vec3, Web};
use flesh_mesh::{Density, Surface};

/// The web between a thumb and a fat palm can lie in the flesh and only lift the skin a bit.
#[test]
fn a_web_that_lies_in_the_flesh_is_no_sheet_of_its_own() {
    let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.15, 0.01));
    let mut roots = Vec::new();
    for (name, y) in [("low", -0.045), ("high", 0.045)] {
        let mut from = Armature::ROOT;
        for (i, x) in [0.05, 0.25, 0.4].into_iter().enumerate() {
            let joint = Joint::new(Vec3::new(x, y, 0.0), 0.06, 0.01);
            from = body.grow(from, format!("{name}.{i}"), joint, Bone::default());
        }
        roots.push([(1, 0.0), (2, 0.9)].map(|(i, along)| Root {
            home: format!("{name}.{i}").into(),
            along,
            offset: Vec3::ZERO,
        }));
    }
    let [low, high] = [0, 1].map(|i: usize| roots[i].to_vec());
    body.add_web(Web {
        name: "skin".into(),
        sides: [low, high],
        thickness: 0.012,
        hollow: 0.2,
    });
    let field = body.compile().unwrap();
    assert!(!field.webs().is_empty());
    let density = Density {
        edge: 0.03,
        cuts: 1,
    };
    for mesh in flesh_mesh::mesh(Surface::skin(&field), density).unwrap() {
        assert_eq!(mesh.points.len(), mesh.quads.len() + 2);
    }
}
