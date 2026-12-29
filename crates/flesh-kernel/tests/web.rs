//! Thin skin between bones.

use flesh_kernel::{Armature, Bone, Field, Joint, Pose, Quat, Root, Scar, Vec3, Web};

const RAYS: usize = 4;

/// A fin of long thin rays that leave a palm side by side, with skin between them.
fn fin() -> Armature {
    let mut body = Armature::new("palm", Joint::new(Vec3::ZERO, 0.08, 0.05));
    for ray in 0..RAYS {
        let turn = Quat::from_rotation_z(0.9 - 0.6 * ray as f32);
        let joint = |out: f32| Joint::new(turn * Vec3::Y * out, 0.012, 0.01);
        let name = |i: u32| format!("ray{ray}.{i}");
        let base = body.sprout(Armature::ROOT, None, name(0), joint(0.05));
        let middle = body.grow(base, name(1), joint(0.2), Bone::default());
        body.grow(middle, name(2), joint(0.4), Bone::default());
    }
    for ray in 1..RAYS {
        body.add_web(web(ray));
    }
    body
}

fn web(ray: usize) -> Web {
    let spot = |ray: usize, i: u32, along: f32| Root {
        home: format!("ray{ray}.{i}").into(),
        along,
        offset: Vec3::ZERO,
    };
    Web {
        name: format!("web{ray}").into(),
        sides: [ray - 1, ray].map(|ray| vec![spot(ray, 1, 0.0), spot(ray, 2, 0.9)]),
        thickness: 0.003,
        hollow: 0.3,
    }
}

/// The fin with its rays swung together, from 0 for open to 1 for shut.
fn closing(body: &Armature, shut: f32) -> Field {
    let mut pose = Pose::default();
    for ray in 0..RAYS {
        let joint = body.find(&format!("ray{ray}.0")).unwrap();
        pose.bend(
            joint,
            Quat::from_rotation_z((0.6 * ray as f32 - 0.9) * shut),
        );
    }
    body.compile_posed(&pose).unwrap()
}

fn is_solid(flesh: &Field, x: f32, y: f32) -> bool {
    let (from, ray) = (Vec3::new(x, y, 1.0), -Vec3::Z);
    flesh.raycast(from, ray).is_some()
}

#[test]
fn a_fin_stays_whole_while_it_closes() {
    let body = fin();
    for step in 0..=9 {
        let shut = step as f32 * 0.1;
        let flesh = closing(&body, shut);
        // Along an arc across all the rays there is no hole.
        let edge = 0.85 * (1.0 - shut);
        for i in 0..=80 {
            let turn = edge * (i as f32 / 40.0 - 1.0);
            let (x, y) = (0.24 * turn.sin(), 0.24 * turn.cos());
            assert!(is_solid(&flesh, x, y), "a hole at {turn} when {shut} shut");
        }
    }
    let mut bare = fin();
    for ray in 1..RAYS {
        assert!(bare.remove_web(&format!("web{ray}")));
    }
    assert!(!is_solid(&bare.compile().unwrap(), 0.0, 0.24));
}

#[test]
fn the_distance_to_skin_never_reaches_past_it() {
    let body = fin();
    for shut in [0.0, 0.4, 0.8] {
        let flesh = closing(&body, shut);
        for web in flesh.webs() {
            let panel = &web.panel;
            let surface: Vec<_> = (0..=120)
                .flat_map(|u| (0..=60).map(move |v| [u as f32 / 120.0, v as f32 / 60.0]))
                .map(|[u, v]| panel.point(u, v))
                .collect();
            for i in 0..150 {
                let i = i as f32;
                let out = Vec3::new((i * 1.7).sin(), (i * 2.3).sin(), (i * 3.1).sin());
                let p = panel.center + out * panel.radius;
                let near = surface.iter().map(|q| q.distance(p));
                let near = near.fold(f32::INFINITY, f32::min) - panel.thick[1];
                let told = panel.distance(p);
                assert!(
                    told < near + 0.006,
                    "{told} is past {near} when {shut} shut"
                );
                assert!(panel.at_least(p) <= told + 1e-5);
            }
        }
    }
}

#[test]
fn a_scar_on_the_skin_goes_along_when_it_folds() {
    let body = fin();
    let open = closing(&body, 0.0);
    let mut scar = Scar::new(0.006);
    for i in 0..=60 {
        let x = 0.12 * (i as f32 / 30.0 - 1.0);
        let p = open.raycast(Vec3::new(x, 0.24, 1.0), -Vec3::Z).unwrap();
        assert!(scar.push(&open, p), "it breaks off at {x}");
    }
    for shut in [0.0, 0.3, 0.6] {
        let flesh = closing(&body, shut);
        let strand = scar.strand(&flesh);
        assert!(strand.points().len() > 15);
        for point in strand.points() {
            let gap = flesh.distance(point.position).value;
            assert!(
                gap.abs() < 3e-3,
                "it is {gap} off the skin when {shut} shut"
            );
        }
        let links = strand.points().windows(2);
        let longest = links.map(|link| link[0].position.distance(link[1].position));
        assert!(longest.fold(0.0, f32::max) < 0.03);
    }
}

#[test]
fn skin_goes_with_the_bones_that_hold_it() {
    let mut body = fin();
    // Without a tip on one side, it hangs from what is left there.
    body.remove(body.find("ray1.2").unwrap());
    assert_eq!(body.webs().len(), 3);
    assert_eq!(&*body.webs()[0].sides[1][1].home, "ray1.1");
    assert!(is_solid(&body.compile().unwrap(), 0.05, 0.15));
    body.remove(body.find("ray1.1").unwrap());
    let left: Vec<_> = body.webs().iter().map(|web| &*web.name).collect();
    assert_eq!(left, ["web3"]);
}

#[test]
fn skin_can_run_from_a_limb_to_the_body() {
    let joint = |x: f32, y: f32| Joint::new(Vec3::new(x, y, 0.0), 0.04, 0.02);
    let mut body = Armature::new("hip", joint(0.0, 0.0));
    let chest = body.grow(Armature::ROOT, "chest", joint(0.0, 0.5), Bone::default());
    let shoulder = body.sprout(chest, None, "arm.0", joint(0.03, 0.48));
    let elbow = body.grow(shoulder, "arm.1", joint(0.3, 0.45), Bone::default());
    body.grow(elbow, "arm.2", joint(0.6, 0.3), Bone::default());
    let spot = |home: &str, along| Root {
        home: home.into(),
        along,
        offset: Vec3::ZERO,
    };
    body.add_web(Web {
        name: "wing".into(),
        sides: [
            vec![spot("arm.1", 0.1), spot("arm.2", 1.0)],
            vec![spot("chest", 0.9), spot("chest", 0.1)],
        ],
        thickness: 0.004,
        hollow: 0.2,
    });
    let flesh = body.compile().unwrap();
    assert!(is_solid(&flesh, 0.2, 0.3));
    assert!(!is_solid(&flesh, 0.5, 0.05));
    let web = flesh.web_at(Vec3::new(0.2, 0.3, 0.0)).unwrap();
    assert_eq!(&*web.web, "wing");
}
