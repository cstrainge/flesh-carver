//! The creatures in `models/` have what they are meant to have.

use std::path::Path;

use flesh_creature::Document;

#[test]
fn the_people_have_round_rows_of_teeth() {
    for name in ["man", "woman"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../models")
            .join(name)
            .with_extension("flesh");
        let creature = Document::open(&path).unwrap();
        let body = creature.build();
        let field = body.armature.unwrap().compile().unwrap();
        let head = field.heads().iter().find(|head| head.mouth.is_some());
        let head = head.unwrap();
        for is_lower in [false, true] {
            // Of one half, from the corner of the mouth to the front.
            let row = head.teeth.iter().filter(|tooth| tooth.is_lower == is_lower);
            let sides: Vec<f32> = row.map(|tooth| tooth.root.x.abs()).collect();
            let [first, .., last] = sides[..] else {
                panic!("the {name} has no teeth");
            };
            // Halfway, a round row is much further out than one that runs straight to a point.
            let middle = sides[sides.len() / 2];
            let straight = 0.5 * (first + last);
            assert!(middle > 1.2 * straight, "the {name}'s teeth: {sides:?}");
        }
    }
}
