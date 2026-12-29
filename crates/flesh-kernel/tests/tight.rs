use flesh_kernel::*;
use std::time::Instant;
#[test]
fn spike() {
    let joint = |y: f32, r: f32| Joint::new(Vec3::Y * y, r, 0.02);
    let mut body = Armature::new("pelvis", joint(0.0, 0.12));
    let bone = || Bone {
        sections: [CrossSection::new(1.35, 0.0, 0.0); 2],
        ..Bone::default()
    };
    let root = body.find("pelvis").unwrap();
    let belly = body.grow(root, "belly", joint(0.22, 0.115), bone());
    let _ = body.grow(belly, "chest", joint(0.5, 0.13), bone());
    for tight in [0.0, 0.3, 0.6, 1.0] {
        body.set_tight(tight);
        let rest = body.compile().unwrap();
        let mut clay = Clay::new(rest.clone());
        let t = Instant::now();
        clay.follow(&rest, &[]);
        eprintln!(
            "{tight}: {:?} pages {} high {} depth {} slope {}",
            t.elapsed(),
            clay.pages().len(),
            clay.high(),
            clay.depth(),
            clay.slope()
        );
    }
}
