//! Thin skin between bones.

use flesh_kernel::{Armature, Bone, Field, Joint, Pose, Quat, Root, Scar, Vec3, Web, WebPanel};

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
        hangs: false,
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
        hangs: false,
    });
    let flesh = body.compile().unwrap();
    assert!(is_solid(&flesh, 0.2, 0.3));
    assert!(!is_solid(&flesh, 0.5, 0.05));
    let web = flesh.web_at(Vec3::new(0.2, 0.3, 0.0)).unwrap();
    assert_eq!(&*web.web, "wing");
}

/// A plain wing: an arm with three long fingers, and skin from finger to finger and from the
/// last one and the arm to the body.
fn wing() -> Armature {
    let joint = |x: f32, y: f32, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.4 * radius);
    let mut body = Armature::new("hip", joint(0.0, -0.8, 0.09));
    let chest = body.grow(
        Armature::ROOT,
        "chest",
        joint(0.0, 0.1, 0.11),
        Bone::default(),
    );
    let shoulder = body.sprout(chest, None, "arm.0", joint(0.1, 0.0, 0.05));
    let elbow = body.grow(
        shoulder,
        "arm.1",
        joint(0.45, -0.15, 0.035),
        Bone::default(),
    );
    let wrist = body.grow(elbow, "arm.2", joint(1.0, 0.2, 0.025), Bone::default());
    for (finger, (turn, long)) in [(20.0_f32, 1.3), (-25.0, 1.2), (-65.0, 1.0)]
        .into_iter()
        .enumerate()
    {
        let (sin, cos) = turn.to_radians().sin_cos();
        let mut last = wrist;
        for i in 0..4 {
            let far = 0.02 + long * i as f32 / 3.0;
            let at = joint(1.0 + far * cos, 0.2 + far * sin, 0.013 - 0.002 * i as f32);
            let name = format!("finger{finger}.{i}");
            last = match i {
                0 => body.sprout(last, None, name, at),
                _ => body.grow(last, name, at, Bone::default()),
            };
        }
    }
    let mut add = |name: &str, sides| {
        body.add_web(Web {
            name: name.into(),
            sides,
            thickness: 0.0025,
            hollow: 0.35,
            hangs: name == "arm",
        })
    };
    let finger = |i: usize| {
        vec![
            Root::on(format!("finger{i}.1"), 0.0),
            Root::on(format!("finger{i}.3"), 0.97),
        ]
    };
    add("tip", [finger(0), finger(1)]);
    add("middle", [finger(1), finger(2)]);
    add(
        "arm",
        [
            vec![Root::on("arm.2", 1.0), Root::on("arm.1", 0.0)],
            vec![Root::on("finger2.3", 0.97), Root::on("chest", 0.1)],
        ],
    );
    body
}

/// The wing from 0, spread, to 1, folded for walking.
fn folding(body: &Armature, shut: f32) -> Field {
    let mut pose = Pose::default();
    for (joint, turn) in [
        ("arm.0", -57.0_f32),
        ("arm.1", 110.0),
        ("finger0.0", -147.0),
        ("finger1.0", -105.0),
        ("finger2.0", -69.0),
    ] {
        let turn = Quat::from_rotation_z((turn * shut).to_radians());
        pose.bend(body.find(joint).unwrap(), turn);
    }
    body.compile_posed(&pose).unwrap()
}

/// All skin of the wing, as places in the middle of it: panel, `u`, `v` and where.
fn skin(flesh: &Field, steps: usize) -> Vec<(usize, f32, f32, Vec3)> {
    let mut all = Vec::new();
    for (i, web) in flesh.webs().iter().enumerate() {
        for k in 0..=steps * steps {
            let [u, v] = [k / steps, k % steps].map(|x| x as f32 / steps as f32);
            all.push((i, u, v, web.panel.point(u, v)));
        }
    }
    all
}

#[test]
fn a_wing_folds_without_a_jump() {
    let body = wing();
    const STEPS: usize = 200;
    let mut before: Vec<Vec<Vec3>> = Vec::new();
    let mut worst = (0.0, 0);
    for step in 0..=STEPS {
        let flesh = folding(&body, step as f32 / STEPS as f32);
        let now: Vec<Vec3> = skin(&flesh, 12).into_iter().map(|(.., p)| p).collect();
        if let [.., first, second] = &before[..] {
            // How much faster or slower it suddenly gets.
            for ((a, b), c) in first.iter().zip(second).zip(&now) {
                let jerk = (*a + *c - 2.0 * *b).length();
                if jerk > worst.0 {
                    worst = (jerk, step);
                }
            }
        }
        before.push(now);
    }
    // The tip of the longest finger goes some 2 cm in a step.
    assert!(worst.0 < 0.004, "{worst:?}");
}

#[test]
fn a_folded_wing_keeps_its_skin_and_never_goes_through_itself() {
    let body = wing();
    let spread = folding(&body, 0.0);
    let wide = |web: &WebPanel| {
        let [_, a, _, b] = web.panel.corners;
        a.distance(b)
    };
    for step in 0..=10 {
        let flesh = folding(&body, step as f32 / 10.0);
        let bones = flesh.without_webs(|_| true);
        let webs = flesh.webs();
        for (web, before) in webs.iter().zip(spread.webs()) {
            let at = |i| web.panel.point(i as f32 / 2000.0, 1.0);
            let long: f32 = (0..2000).map(|i| at(i).distance(at(i + 1))).sum();
            // It draws itself together to a third, and the rest is in the pleats.
            let (now, rest) = (wide(web), wide(before));
            assert!(
                long > 0.95 * now.max(0.3 * rest),
                "{step}: {long}, {now} of {rest}"
            );
        }
        for (i, u, v, p) in skin(&flesh, 24) {
            // Between closed fingers it is hidden in them.
            if !(0.1..0.9).contains(&u) || v < 0.1 || bones.distance(p).value < 0.0 {
                continue;
            }
            for web in webs {
                let is_other = webs[i].web != web.web || webs[i].strip != web.strip;
                let goes_through = is_other && web.panel.distance(p) < 0.0;
                assert!(
                    !goes_through,
                    "{step}: {} goes through {}",
                    webs[i].web, web.web
                );
            }
        }
    }
}
