use std::{f32::consts::TAU, sync::Arc};

use flesh_kernel::{
    Armature, Bone, Brush, Clay, Expression, Eye, Field, Head, HeadMap, Joint, Mouth, Pose,
    PosedHead, Quat, Recipe, Scar, Tug, Vec2, Vec3,
};

/// The skin of the deer in `pieces`.
fn deer_map() -> Arc<HeadMap> {
    let file = include_str!("../../flesh-creature/pieces/deer.flesh");
    let list = |name: &str| {
        let from = file.find(&format!("{name} = [")).unwrap();
        file[from..].split_once('[').unwrap().1
    };
    let numbers = |text: &str| -> Vec<f32> {
        let numbers = text.split(|c: char| !(c.is_ascii_digit() || c == '.'));
        numbers.filter_map(|number| number.parse().ok()).collect()
    };
    let rows = list("skin").split("ends").next().unwrap();
    let spokes = numbers(rows.split(']').next().unwrap()).len();
    let ends = numbers(list("ends").split(']').next().unwrap());
    HeadMap::new(numbers(rows), spokes, [ends[0], ends[1]]).unwrap()
}

/// A neck with a deer's head on it.
fn neck() -> Armature {
    let joint = |y: f32, z: f32, radius: f32| Joint::new(Vec3::new(0.0, y, z), radius, 0.03);
    let mut armature = Armature::new("chest", joint(0.0, 0.0, 0.07));
    let neck = armature.grow(
        Armature::ROOT,
        "neck",
        joint(0.3, 0.1, 0.045),
        Bone::default(),
    );
    armature.grow(neck, "nose", joint(0.28, 0.35, 0.02), Bone::default());
    armature.add_head(Head {
        name: "head".into(),
        home: "nose".into(),
        map: deer_map(),
        overhang: Head::OVERHANG,
        up: Vec3::Y,
        softness: 0.12,
        mouth: None,
    });
    armature
}

/// The same, nodding.
fn on_a_neck(nod: f32) -> Field {
    let armature = neck();
    let mut pose = Pose::default();
    pose.bend(armature.find("neck").unwrap(), Quat::from_rotation_x(nod));
    armature.compile_posed(&pose).unwrap()
}

fn deer() -> PosedHead {
    on_a_neck(0.4).heads()[0].clone()
}

/// The same with a mouth, from shut to wide open, and as odd as they get.
fn open_wide(mouth: Mouth) -> Mouth {
    Mouth { open: 0.8, ..mouth }
}

fn mouths() -> Vec<(Mouth, Field)> {
    let usual = Mouth::default();
    let odd = Mouth {
        line: 0.2,
        corner: 0.42,
        open: Mouth::WIDEST,
        smile: 1.0,
        teeth: Mouth::MOST_TEETH,
        long: 0.08,
        fangs: 1.0,
        ..usual
    };
    // Like a crocodile's.
    let wavy = [0.0, -0.03, 0.02, -0.01, 0.03, -0.03, 0.01, 0.0];
    let snap = Mouth {
        hinge: Vec2::new(0.02, 0.0),
        corner: 0.3,
        lips: std::array::from_fn(|i| wavy.get(i).copied().unwrap_or(0.0)),
        bends: wavy.len(),
        overbite: 1.0,
        tongue: 1.0,
        open: 0.3,
        ..usual
    };
    // On the underside, like a ray's.
    let under = Mouth {
        line: 1.6,
        hinge: Vec2::new(0.45, 0.1),
        corner: 0.6,
        open: 0.4,
        ..usual
    };
    let cheeky = Mouth {
        corner: 0.7,
        cheeks: 0.25,
        throat: 1.0,
        round_corners: 0.03,
        open: 0.5,
        ..usual
    };
    // Gums on their own, and in an arch.
    let gummy = Mouth {
        gums: 0.05,
        ridges: 1.0,
        tongue: 1.0,
        open: 0.5,
        ..usual
    };
    let human = Mouth {
        gums: 0.05,
        blunt: 1.0,
        flat: 1.0,
        tongue: 0.6,
        ..cheeky
    };
    let stretched = Mouth {
        gullet: 1.0,
        folds: 1.0,
        cheeks: 0.15,
        ..open_wide(usual)
    };
    let open = |open: f32| Mouth { open, ..usual };
    let mouths = [
        usual,
        open(0.3),
        open(0.9),
        odd,
        Mouth { smile: -1.0, ..odd },
        snap,
        cheeky,
        stretched,
        gummy,
        human,
        under,
    ];
    let with = |mouth: Mouth| {
        let mut armature = neck();
        armature.head_mut("head").unwrap().mouth = Some(mouth);
        (mouth, armature.compile().unwrap())
    };
    mouths.map(with).into()
}

/// Points around a head, the same every time.
fn points(head: &PosedHead) -> impl Iterator<Item = Vec3> {
    let (center, radius) = head.bounding_sphere();
    let spread = move |i: usize, step: f64| ((i as f64 * step).fract() * 2.0 - 1.0) as f32;
    (1..20_000).map(move |i| {
        let p = Vec3::new(
            spread(i, 0.8191725),
            spread(i, 0.6710436),
            spread(i, 0.5497005),
        );
        center + p * radius * 1.3
    })
}

#[test]
fn both_sides_are_the_same() {
    let head = deer();
    for p in points(&head) {
        let q = head.posed.turn.inverse() * (p - head.posed.origin);
        let other = head.posed.origin + head.posed.turn * (q * Vec3::new(-1.0, 1.0, 1.0));
        let gap = head.distance(p).value - head.distance(other).value;
        assert!(gap.abs() < 1e-5, "{gap} at {q}");
    }
}

#[test]
fn never_changes_faster_than_it_says() {
    let head = deer();
    let slope = head.slope();
    assert!(slope < 2.5, "{slope}");
    for p in points(&head) {
        let here = head.distance(p).value;
        // No ray ever goes deep inside.
        if here < -0.005 {
            continue;
        }
        for e in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE.normalize()] {
            let there = head.distance(p + e * 1e-3).value;
            let steep = (there - here).abs() / 1e-3;
            assert!(steep <= slope + 1e-3, "{steep} > {slope}, {here} away");
        }
    }
}

#[test]
fn stays_inside_its_sphere() {
    let head = deer();
    let (center, radius) = head.bounding_sphere();
    for p in points(&head) {
        assert!(head.distance(p).value > 0.0 || p.distance(center) <= radius);
    }
}

#[test]
fn has_the_proportions_of_a_deer() {
    let map = deer_map();
    let wide = |along: f32| map.radius(along, 0.4);
    // The skull is widest around the eyes, and the muzzle is slim.
    assert!(wide(0.45) > 1.6 * wide(0.85));
    // The jaw is deepest in the cheek, and gets shallow toward the chin.
    assert!(map.radius(0.4, 0.95) > 1.3 * map.radius(0.85, 0.95));
}

#[test]
fn turns_with_its_bone() {
    let [still, nodding] = [0.0, 0.7].map(on_a_neck);
    let [a, b] = [&still, &nodding].map(|field| &field.heads()[0]);
    assert_eq!(a.rest, a.posed);
    assert_eq!(a.rest, b.rest);
    // The nose is at the end of the bone, with the top of the head up.
    let nose = a.posed.origin + a.posed.turn * Vec3::Z * a.posed.length;
    assert!(nose.distance(Vec3::new(0.0, 0.28, 0.35)) < 1e-5);
    assert!((a.posed.turn * Vec3::Y).y > 0.95);
    for p in points(a) {
        let carried =
            b.posed.origin + b.posed.turn * (a.posed.turn.inverse() * (p - a.posed.origin));
        let gap = a.distance(p).value - b.distance(carried).value;
        assert!(gap.abs() < 1e-5, "{gap}");
    }
}

#[test]
fn melts_into_the_neck() {
    let field = on_a_neck(0.0);
    let (center, radius) = field.bounding_sphere();
    for p in points(&field.heads()[0]) {
        let here = field.distance(p);
        assert!(here.value <= field.heads()[0].distance(p).value + 1e-6);
        assert!(here.value > 0.0 || p.distance(center) <= radius);
        if here.value < -0.005 {
            continue;
        }
        let there = field.distance(p + Vec3::Y * 1e-3).value;
        assert!((there - here.value).abs() / 1e-3 <= here.slope + 1e-3);
    }
}

#[test]
fn a_pull_takes_the_skin_along_and_leaves_the_rest() {
    let deer = deer_map();
    // The brow, the cheek, the top of the snout and the chin, both ways.
    for (along, around) in [(0.45, 0.25), (0.4, 0.6), (0.8, 0.0), (0.85, 1.0)] {
        for by in [0.75, 1.4] {
            let pulled = deer.pull(along, around, by, 0.13);
            let grown = |along, around| pulled.radius(along, around) / deer.radius(along, around);
            assert!((grown(along, around) - by).abs() < 0.03, "{along} {around}");
            let far = if along < 0.6 { 1.0 } else { 0.0 };
            assert!((grown(far, 1.0 - around) - 1.0).abs() < 0.03);
            // Pulling it back again makes it the deer that it was.
            let back = pulled.pull(along, around, 1.0 / by, 0.13);
            assert!((back.radius(along, around) / deer.radius(along, around) - 1.0).abs() < 0.03);
            assert!(pulled.slope() < 3.0, "{}", pulled.slope());
        }
    }
}

#[test]
fn an_end_goes_out_and_the_rest_stays() {
    let mut armature = neck();
    let mut head = armature.heads()[0].clone();
    head.mouth = Some(Mouth::default());
    *armature.head_mut(&head.name.clone()).unwrap() = head.clone();
    let field = armature.compile().unwrap();
    let was = field.heads()[0].posed;
    for (end, by) in [(1, 0.2), (0, 0.2), (1, -0.1)] {
        let longer = head.stretched(end, by).unwrap();
        *armature.head_mut(&head.name).unwrap() = longer;
        let field = armature.compile().unwrap();
        let now = field.heads()[0].posed;
        let by = by.max(-head.overhang[end]);
        assert!(
            (now.length / was.length - 1.0 - by).abs() < 1e-3,
            "{end} {by}"
        );
        let ends = [was, now].map(|at| {
            let front = at.turn * Vec3::Z * at.length;
            [at.origin, at.origin + front]
        });
        // Only that end moved, and the skin near the other is where it was.
        assert!(ends[0][1 - end].distance(ends[1][1 - end]) < 1e-3);
        for along in [0.1, 0.25] {
            let along = if end == 0 { 1.0 - along } else { along };
            for up in [Vec3::Y, Vec3::X, Vec3::NEG_Y] {
                let from = was.origin + was.turn * (Vec3::Z * along + up) * was.length;
                let out = |field: &Field| field.heads()[0].distance(from).value;
                let same = head.mouth.is_none() || up != Vec3::NEG_Y;
                let off = (out(&field) - out(&neck().compile().unwrap())).abs();
                assert!(
                    !same || off < 0.02 * was.length,
                    "{end} {by} {along} {up} {off}"
                );
            }
        }
    }
    // However far it is pulled, it can still be built.
    for by in [5.0, -5.0, 5.0, 0.3] {
        for end in [0, 1] {
            head = head.stretched(end, by).unwrap();
            *armature.head_mut(&head.name).unwrap() = head.clone();
            armature.compile().unwrap();
        }
    }
}

#[test]
fn no_pull_turns_a_head_inside_out() {
    let mut wild = deer_map();
    for i in 0..12 {
        let by = if i % 2 == 0 { 0.0 } else { 100.0 };
        let around = (i % 5) as f32 / 4.0;
        wild = wild.pull(i as f32 / 11.0, around, by, 0.13);
        assert!(wild.radii().iter().all(|radius| *radius > 0.0));
        assert!(wild.slope() < 15.0, "{}", wild.slope());
    }

    let mut map = deer_map();
    for i in 0..60 {
        let by = if i % 2 == 0 { 0.2 } else { 4.0 };
        let around = (i % 5) as f32 / 4.0;
        map = map.pull((i % 12) as f32 / 11.0, around, by, 0.03);
        if map.slope() > 6.0 {
            break;
        }
    }
    assert!(map.radii().iter().all(|radius| *radius > 0.0));
    assert!(map.slope() < 15.0, "{}", map.slope());
    // However steep it is somewhere, it can still be pulled.
    assert!(map.slope() > 6.0, "{}", map.slope());
    let pulled = map.pull(0.5, 0.5, 1.2, 0.2);
    assert!(pulled.radius(0.5, 0.5) > 1.1 * map.radius(0.5, 0.5));
}

/// A face that looks down from its line, with a nose.
fn face() -> Head {
    let radius = |along: f32, around: f32| {
        let [a, b] = [(along - 0.6) / 0.02, (1.0 - around) / 0.05];
        let [c, d] = [(along - 0.4) / 0.25, (1.0 - around) / 0.4];
        let nose = 0.2 * (-0.5 * (a * a + b * b)).exp();
        0.3 + 0.08 * (-0.5 * (c * c + d * d)).exp() + nose
    };
    let mut head = neck().heads()[0].clone();
    head.map = HeadMap::around(radius, [0.2, 0.2]).unwrap();
    head.mouth = Some(Mouth {
        hinge: Vec2::new(0.37, -0.04),
        line: 1.5,
        corner: 0.62,
        teeth: 8,
        blunt: 1.0,
        flat: 1.0,
        thick: 2.2,
        ..Mouth::default()
    });
    head
}

#[test]
fn a_mouth_goes_along_when_a_snout_is_pulled_out_of_a_face() {
    let face = face();
    let mouth = face.mouth.unwrap();
    // Where the lips meet in front.
    let front = |head: &Head, along: f32| Vec3::new(0.0, -head.map.radius(along, 1.0), along);
    let above = |head: &Head, along: f32| head.mouth.unwrap().from_lips(front(head, along))[1];
    let [mut low, mut high] = [0.2, 0.5];
    for _ in 0..20 {
        let middle = 0.5 * (low + high);
        if above(&face, middle) < 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    for by in [1.2, 1.6, 2.2] {
        let pulled = face.pulled(low, 1.0, by, 0.15);
        let long = pulled.map.radius(low, 1.0) / face.map.radius(low, 1.0);
        assert!((long / by - 1.0).abs() < 0.02, "{by} {long}");
        let off = above(&pulled, low);
        assert!(off.abs() < 0.01, "{by} {off}");
        // All the teeth are still behind the lips, and reach into the snout.
        let mut armature = neck();
        *armature.head_mut(&face.name).unwrap() = pulled.clone();
        let field = armature.compile().unwrap();
        let teeth = &field.heads()[0].teeth;
        assert_eq!(teeth.len(), 16);
        let away = |q: Vec3| {
            let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
            q.x.hypot(q.y) / pulled.map.radius(q.z, around)
        };
        assert!(teeth.iter().all(|tooth| away(tooth.tip) < 1.0));
        let furthest = teeth.iter().map(|tooth| away(tooth.root));
        assert!(furthest.fold(0.0, f32::max) > 0.85);
    }
    // A pull somewhere else leaves it alone.
    assert_eq!(face.pulled(0.9, 0.0, 1.1, 0.05).mouth, Some(mouth));
}

#[test]
fn a_pull_slides_the_skin_and_leaves_the_middle() {
    let face = face().map;
    // With a nose.
    let nose = [0.55, 1.0];
    let face = face.pull(nose[0], nose[1], 1.4, 0.06);
    let from = [0.5, 0.82];
    let slid = |slide: [f32; 2]| face.flowed(from, 1.0, slide, 0.08);
    for slide in [[0.0, -0.06], [0.08, 0.0], [-0.08, 0.0], [0.05, -0.04]] {
        let (map, flow) = slid(slide);
        let to = flow.to(from);
        // The skin in hand goes where the hand goes, and stays as far out as it was.
        let off = [0, 1].map(|k| to[k] - from[k] - slide[k]);
        assert!(off[0].hypot(off[1]) < 0.012, "{slide:?} {off:?}");
        let grown = map.radius(to[0], to[1]) / face.radius(from[0], from[1]);
        assert!((grown - 1.0).abs() < 0.02, "{slide:?} {grown}");
        // The nose is still one, where it was.
        for along in [0.5, 0.55, 0.6] {
            let grown = map.radius(along, 1.0) / face.radius(along, 1.0);
            assert!((grown - 1.0).abs() < 0.1, "{slide:?} {along} {grown}");
        }
        assert!(map.slope() < 3.5, "{}", map.slope());
    }
    // The further it goes, the more skin comes along.
    let beside = [0.5 + 0.2, 0.82];
    let went = |by: f32| slid([by, 0.0]).1.to(beside)[0] - beside[0];
    assert!(went(0.02) < 0.002, "{}", went(0.02));
    assert!(went(0.12) > 0.03, "{}", went(0.12));
}

#[test]
fn a_snout_comes_forward_without_swelling() {
    // As people hold their heads, the face looks to the bottom of the map.
    let face = face().map;
    let at = |map: &HeadMap, along: f32, around: f32| {
        let (sin, cos) = (around * std::f32::consts::PI).sin_cos();
        map.radius(along, around) * Vec2::new(sin, cos)
    };
    let from = [0.6, 0.85];
    let hold = at(&face, from[0], from[1]);
    // Seen from the side, the hand pulls it straight down on the screen.
    let down = Vec2::new(0.0, -0.3);
    let out = hold.normalize();
    let by = 1.0 + down.dot(out) / hold.length();
    let side = down.dot(Vec2::new(out.y, -out.x)) / (std::f32::consts::PI * hold.length());
    let (map, flow) = face.flowed(from, by, [0.0, side], 0.1);
    let to = flow.to(from);
    let went = at(&map, to[0], to[1]) - hold;
    assert!((went - down).length() < 0.04, "{went}");
    // Nothing gets wider than it was.
    let widest = |map: &HeadMap, along: f32| {
        let around = (0..=40).map(|i| at(map, along, i as f32 / 40.0).x);
        around.fold(0.0, f32::max)
    };
    for along in [0.4, 0.5, 0.6, 0.7, 0.8] {
        let [was, is] = [&face, &*map].map(|map| widest(map, along));
        assert!(is < 1.04 * was, "{along} {was} {is}");
    }
}

#[test]
fn a_mouth_gets_wider_and_its_lips_stay() {
    let mouth = Mouth::default().bent(0.6, 0.03, 0.05);
    let wider = mouth.with_corner(mouth.corner - 0.15);
    assert!((mouth.corner - wider.corner - 0.15).abs() < 1e-6);
    for ahead in [0.2, 0.5, 0.6, 0.9] {
        let along = mouth.corner + ahead * (1.0 - mouth.corner);
        let q = Vec3::Z * along;
        let [was, is] = [mouth, wider].map(|mouth| mouth.from_lips(q)[1]);
        assert!((was - is).abs() < 3e-3, "{ahead} {was} {is}");
    }
}

/// The same with an eye on its left cheek.
fn seeing(open: f32, nod: f32) -> Field {
    let bare = on_a_neck(0.0);
    let from = Vec3::new(1.0, 0.33, 0.2);
    let hit = bare.raycast(from, Vec3::new(-1.0, -0.03, 0.0).normalize());
    let mut eye = Eye::on("eye", &bare, hit.unwrap(), 0.012).unwrap();
    // It goes with the head, however near the neck is.
    assert_eq!(&*eye.home, "nose");
    eye.open = open;
    let mut armature = neck();
    armature.add_eye(eye);
    let mut pose = Pose::default();
    pose.bend(armature.find("neck").unwrap(), Quat::from_rotation_x(nod));
    armature.compile_posed(&pose).unwrap()
}

#[test]
fn an_eye_shows_between_its_lids() {
    for nod in [0.0, 0.5] {
        for (open, shows) in [(1.0, true), (0.5, true), (0.0, false)] {
            let field = seeing(open, nod);
            let eye = &field.eyes()[0];
            let out = eye.turn * Vec3::Z;
            // It looks out of the cheek.
            assert!(out.x > 0.7, "{out}");
            let up = eye.turn * Vec3::Y;
            let look = |at: Vec3| field.raycast(at + out * 0.1, -out).unwrap();
            let above = look(eye.center + up * eye.size * 0.2);
            assert_eq!(field.eye_at(above).is_some(), shows, "{open}");
            assert!(
                field
                    .eye_at(look(eye.center + up * eye.size * 1.2))
                    .is_none()
            );
        }
    }
}

/// The same, with something changed about the eye.
fn with_an_opening(change: impl Fn(&mut Eye), pose: &Pose) -> Field {
    let bare = on_a_neck(0.0);
    let hit = bare.raycast(
        Vec3::new(1.0, 0.33, 0.2),
        Vec3::new(-1.0, -0.03, 0.0).normalize(),
    );
    let mut eye = Eye::on("eye", &bare, hit.unwrap(), 0.012).unwrap();
    change(&mut eye);
    let mut armature = neck();
    armature.add_eye(eye);
    armature.compile_posed(pose).unwrap()
}

/// How deep a hole is in the middle of an opening, relative to its size.
fn deep(field: &Field, at: Vec2) -> f32 {
    let eye = &field.eyes()[0];
    let out = eye.turn * Vec3::Z;
    let from = eye.center + eye.turn * at.extend(0.0) * eye.size + out * 0.1;
    let hit = field.raycast(from, -out).unwrap();
    eye.skin - (hit - eye.center).dot(out) / eye.size
}

#[test]
fn an_opening_can_be_empty_and_shut_with_any_number_of_lids() {
    for lids in 0..=Eye::MOST_LIDS {
        let hole = |open: f32| {
            let change = |eye: &mut Eye| {
                (eye.has_ball, eye.sunk, eye.lids, eye.open) = (false, Eye::HOLE, lids, open);
                eye.rim = Eye::ring();
            };
            with_an_opening(change, &Pose::default())
        };
        let open = hole(1.0);
        assert!(deep(&open, Vec2::ZERO) > 0.8, "{lids}");
        assert!(open.eye_at(open.eyes()[0].center).is_none());
        assert_eq!(open.eyes()[0].shutting().len(), lids);
        let shut = hole(0.0);
        for i in 0..12 {
            // Not where lids meet, which still shows a line.
            let at = Vec2::from_angle(0.13 + i as f32 * TAU / 12.0) * 0.4;
            let is_shut = deep(&shut, at) < 0.3;
            assert_eq!(is_shut, lids > 0, "{lids} lids at {at}");
        }
    }
}

#[test]
fn an_empty_socket_is_round_behind_lids_that_stay() {
    let with = |has_ball: bool, open: f32, lift: f32| {
        let change = |eye: &mut Eye| {
            (eye.has_ball, eye.is_socket) = (has_ball, !has_ball);
            (eye.open, eye.depth) = (open, 1.5);
            eye.lift = [0.0, 0.0, lift, 0.0, 0.0, 0.0, 0.0, 0.0].into();
        };
        with_an_opening(change, &Pose::default())
    };
    let hollow = with(false, 1.0, 0.0);
    let eye = &hollow.eyes()[0];
    // Taking the ball out leaves the lids as they were.
    let whole = with(true, 1.0, 0.0);
    for up in [-1.1, -0.8, 0.95, 1.2] {
        let out = eye.turn * Vec3::Z;
        let from = eye.center + eye.turn * Vec3::Y * (up * eye.size) + out * 0.1;
        let [a, b] = [&hollow, &whole].map(|field| field.raycast(from, -out).unwrap());
        assert!(a.distance(b) < 0.02 * eye.size, "{up}");
    }
    // Behind them it is wider than the opening.
    let at = |q: Vec3| eye.center + eye.turn * q * eye.size;
    for q in [
        Vec3::ZERO,
        Vec3::new(0.0, 0.85, 0.1),
        Vec3::new(0.0, -0.85, 0.1),
    ] {
        assert!(hollow.distance(at(q)).value > 0.0, "{q}");
    }
    assert!(hollow.distance(at(Vec3::new(0.0, 0.9, 0.55))).value < 0.0);
    assert!(hollow.distance(at(Vec3::NEG_Z * 0.9)).value > 0.0);
    assert!(deep(&hollow, Vec2::ZERO) > 1.4);
    // Shut, it cannot be seen.
    assert!(deep(&with(false, 0.0, 0.0), Vec2::Y * 0.3) < 0.3);
    // One lid stands out and the other does not.
    let lifted = with(true, 1.0, 0.4);
    let far = |field: &Field, up: f32| {
        let out = eye.turn * Vec3::Z;
        let from = eye.center + eye.turn * Vec3::Y * (up * eye.size) + out * 0.1;
        (field.raycast(from, -out).unwrap() - eye.center).dot(out) / eye.size
    };
    assert!(far(&lifted, 0.95) > far(&whole, 0.95) + 0.2);
    assert!((far(&lifted, -0.8) - far(&whole, -0.8)).abs() < 0.03);
}

#[test]
fn lids_and_balls_move_on_their_own_in_a_pose() {
    let mut pose = Pose::default();
    pose.open("eye.lid1", Some(0.0));
    pose.open("eye.look_front", Some(0.5));
    pose.open("eye.look_up", Some(0.25));
    let field = with_an_opening(|eye| eye.open = 1.0, &pose);
    let eye = &field.eyes()[0];
    let shows = |up: f32| {
        let out = eye.turn * Vec3::Z;
        let from = eye.center + eye.turn * Vec3::Y * (up * eye.size) + out * 0.1;
        field.eye_at(field.raycast(from, -out).unwrap()).is_some()
    };
    assert!(!shows(0.35) && shows(-0.25));
    let look = eye.gaze * Vec3::Z;
    assert!(look.dot(eye.turn * Vec3::Y) > 0.2);
    // The creature faces along z.
    assert!(look.z > (eye.turn * Vec3::Z).z + 0.2);
    let armature = neck();
    assert!(!armature.opens("eye.lid1"));
}

#[test]
fn no_ray_steps_through_an_eye() {
    let mut fields = [0.0, 0.6, 1.0].map(|open| seeing(open, 0.0)).to_vec();
    for lids in [0, 1, 5] {
        for has_ball in [false, true] {
            let change = |eye: &mut Eye| {
                (eye.has_ball, eye.lids, eye.open, eye.bulge) = (has_ball, lids, 0.4, 1.0);
                eye.sunk = if has_ball { Eye::SUNK } else { Eye::HOLE };
            };
            fields.push(with_an_opening(change, &Pose::default()));
        }
    }
    for (is_socket, lift) in [(true, 0.0), (false, 0.4), (true, 0.4)] {
        for open in [0.0, 0.7, 1.0] {
            let change = |eye: &mut Eye| {
                (eye.has_ball, eye.is_socket, eye.open) = (!is_socket, is_socket, open);
                eye.lift = [0.0, 0.0, lift, 0.5 * lift, 0.0, 0.0, 0.0, 0.0].into();
                eye.depth = 1.6;
            };
            fields.push(with_an_opening(change, &Pose::default()));
        }
    }
    for field in fields {
        let eye = &field.eyes()[0];
        for i in 0..20_000 {
            let spread = |step: f64| ((i as f64 * step).fract() * 4.0 - 2.0) as f32;
            let offset = [0.8191725, 0.6710436, 0.5497005].map(spread);
            let p = eye.center + Vec3::from_array(offset) * eye.size;
            let here = field.distance(p);
            if here.value < -0.002 {
                continue;
            }
            for e in [Vec3::X, Vec3::Y, Vec3::Z] {
                let there = field.distance(p + e * 1e-4).value;
                let steep = (there - here.value).abs() / 1e-4;
                assert!(steep <= here.slope + 0.02, "{steep} > {}", here.slope);
            }
        }
    }
}

#[test]
fn a_mouth_keeps_distances_honest() {
    for (mouth, field) in mouths() {
        let head = &field.heads()[0];
        let (center, radius) = field.bounding_sphere();
        for p in points(head) {
            let here = field.distance(p);
            assert!(
                here.value > 0.0 || p.distance(center) <= radius,
                "{mouth:?}"
            );
            let q = head.inside(p) * Vec3::new(-1.0, 1.0, 1.0);
            let other = head.posed.origin + head.posed.turn * q * head.posed.length;
            assert!((here.value - field.distance(other).value).abs() < 1e-5);
            // No ray ever goes deep inside.
            if here.value < -0.005 {
                continue;
            }
            for e in [Vec3::X, Vec3::Y, Vec3::Z] {
                let there = field.distance(p + e * 1e-3).value;
                let steep = (there - here.value).abs() / 1e-3;
                let q = head.inside(p);
                assert!(
                    steep <= here.slope + 0.01,
                    "{steep} > {} at {q}, {mouth:?}",
                    here.slope
                );
            }
        }
    }
}

#[test]
fn a_jaw_opens_on_its_hinge() {
    let shut = &mouths()[0].1;
    let open = &mouths()[2].1;
    let head = &open.heads()[0];
    let toothless = neck().compile().unwrap();
    let at = |q: Vec3| head.posed.origin + head.posed.turn * q * head.posed.length;
    // Between the jaws, near the front.
    let between = at(Vec3::new(0.0, -0.4, 0.8));
    assert!(shut.distance(at(Vec3::new(0.0, -0.13, 0.8))).value < 0.0);
    assert!(open.distance(at(Vec3::new(0.0, -0.28, 0.8))).value > 0.0);
    assert!(shut.distance(between).value > 0.0);
    // The brow and the back of the neck stay where they were.
    for q in [Vec3::new(0.0, 0.3, 0.4), Vec3::new(0.0, 0.0, -0.3)] {
        assert!((shut.distance(at(q)).value - open.distance(at(q)).value).abs() < 1e-3);
    }
    // Each jaw has its teeth on both sides, and the skin is hard there.
    assert_eq!(head.teeth.len(), 18);
    for tooth in &head.teeth {
        // The root is inside the gum of the shut head.
        let root = head.posed.origin + head.posed.turn * tooth.root * head.posed.length;
        assert!(toothless.heads()[0].distance(root).value < -0.01 * head.posed.length);
    }
    let upper = head.teeth.iter().find(|tooth| !tooth.is_lower).unwrap();
    assert!(open.is_hard_at(at(upper.tip)));
}

#[test]
fn a_mouth_opens_on_the_underside() {
    let (mouth, field) = mouths().pop().unwrap();
    let head = &field.heads()[0];
    let with = |open: f32| {
        let mut armature = neck();
        armature.head_mut("head").unwrap().mouth = Some(Mouth { open, ..mouth });
        armature.compile().unwrap()
    };
    let [shut, wide] = [with(0.0), with(0.6)];
    // Straight down from the hinge is the way in. The jaw is behind it, and swings back.
    let below = |along: f32, up: f32| head.posed.outside(Vec3::new(0.0, up, along));
    let skin = |field: &Field| {
        let far = |along: f32| {
            let steps = (0..400).map(|i| -0.6 + 0.002 * i as f32);
            let mut steps = steps.filter(|up| field.distance(below(along, *up)).value < 0.0);
            steps.next().unwrap()
        };
        [far(0.5), far(0.36)]
    };
    let [snout, jaw] = skin(&shut);
    let [still, dropped] = skin(&wide);
    assert!(
        (snout - still).abs() < 0.01,
        "the snout moved, {snout} to {still}"
    );
    assert!(
        (jaw - dropped).abs() > 0.02,
        "the jaw stayed, {jaw} to {dropped}"
    );
}

#[test]
fn teeth_go_on_inside_of_the_cheeks() {
    let of = |cheeks: f32| {
        let mut armature = neck();
        armature.head_mut("head").unwrap().mouth = Some(Mouth {
            corner: 0.7,
            cheeks,
            ..Mouth::default()
        });
        armature.compile().unwrap()
    };
    let [without, with] = [of(0.0), of(0.25)];
    let first = |field: &Field| field.heads()[0].teeth[0];
    assert!(first(&with).root.z < first(&without).root.z - 0.15);
    let head = &with.heads()[0];
    for q in [Vec3::new(0.0, -0.07, 0.55), Vec3::new(0.03, -0.07, 0.55)] {
        let at = head.posed.outside(q);
        assert!(
            without.distance(at).value < 0.0 && with.distance(at).value > 0.0,
            "{q}"
        );
    }
    // The skin of the cheeks stays whole.
    for along in [0.48, 0.54, 0.6] {
        let from = head.posed.outside(Vec3::new(1.0, -0.07, along));
        let way = head.posed.turn * Vec3::NEG_X;
        let [one, other] = [&without, &with].map(|field| field.raycast(from, way).unwrap());
        assert!(one.distance(other) < 1e-3, "{along}: {one} and {other}");
    }
}

/// The deer's head with a mouth, and the place `along` from the hinge at an angle below the
/// upper lip.
fn between_jaws(mouth: Mouth, along: f32, below: f32) -> (Field, Vec3) {
    let mut armature = neck();
    armature.head_mut("head").unwrap().mouth = Some(mouth);
    let field = armature.compile().unwrap();
    let at = mouth.hinge + Vec2::from_angle(-mouth.line - below) * along;
    let at = field.heads()[0].posed.outside(Vec3::new(0.0, at.y, at.x));
    (field, at)
}

#[test]
fn a_gullet_goes_back_into_the_dark() {
    let mouth = |gullet: f32| {
        let mouth = open_wide(Mouth::default());
        Mouth { gullet, ..mouth }
    };
    let corner = mouth(0.0).corner - mouth(0.0).hinge.x;
    let (plain, at) = between_jaws(mouth(0.0), 0.6 * corner, 0.3);
    assert!(plain.distance(at).value < 0.0);
    let (deep, at) = between_jaws(mouth(1.0), 0.6 * corner, 0.3);
    assert!(deep.distance(at).value > 0.0);
    let (_, front) = between_jaws(mouth(1.0), 2.0 * corner, 0.7);
    let [plain, deep] = [&plain.heads()[0], &deep.heads()[0]];
    assert!(deep.mouth_light(at) < 0.3 * deep.mouth_light(front));
    assert_eq!(plain.mouth_light(at), plain.mouth_light(front));
}

#[test]
fn a_gullet_stays_inside_of_narrow_cheeks() {
    let compiled = |mouth: Option<Mouth>| {
        let mut armature = neck();
        let head = armature.head_mut("head").unwrap();
        for along in [0.5, 0.6, 0.7] {
            head.map = head.map.pull(along, 0.5, 0.5, 0.12);
            head.map = head.map.pull(along, 0.0, 2.0, 0.12);
            head.map = head.map.pull(along, 1.0, 2.0, 0.12);
        }
        head.mouth = mouth;
        armature.compile().unwrap()
    };
    let mouth = |gullet: f32| {
        Some(Mouth {
            gullet,
            cheeks: 0.2,
            ..Mouth::default()
        })
    };
    let heads = [None, mouth(0.0), mouth(1.0)].map(compiled);
    let away = |i: usize, p: Vec3| heads[i].heads()[0].distance(p).value;
    let mut near = 0;
    for p in points(&heads[0].heads()[0]) {
        let before = away(0, p);
        // Under the skin of the cheeks, where the mouth alone leaves some.
        if (-0.006..-0.0005).contains(&before) && away(1, p) < -1e-4 {
            near += 1;
            let after = away(2, p);
            assert!(after < 0.0, "a hole at {p}: {before} {after}");
        }
    }
    assert!(near > 8, "{near}");
}

#[test]
fn skin_sinks_in_only_where_a_jaw_stretches_it() {
    let skin = |open: f32, folds: f32| {
        let mouth = Mouth {
            open,
            folds,
            cheeks: 0.15,
            round_corners: 0.03,
            ..Mouth::default()
        };
        let along = mouth.fold_edge() - 0.04;
        let (field, at) = between_jaws(mouth, along, 0.5 * open);
        let place = field.heads()[0].posed;
        let side = place.turn * Vec3::X;
        // From beside the head to its skin, and on through it.
        let surfaces = |is_out: bool| {
            let is_out_at =
                |away: &f32| field.distance(at + side * *away * place.length).value > 0.0;
            let steps = (0..5000).map(|i| 0.5 - i as f32 * 1e-4);
            let mut steps = steps.skip_while(is_out_at);
            let outside = steps.next().unwrap();
            let inside = steps.find(is_out_at);
            if is_out {
                outside
            } else {
                inside.unwrap_or(0.0)
            }
        };
        [surfaces(true), surfaces(false)]
    };
    assert_eq!(skin(0.0, 0.0), skin(0.0, 1.0));
    let [flat, _] = skin(0.8, 0.0);
    let [sunk, inside] = skin(0.8, 1.0);
    assert!(sunk < flat - 0.02, "{flat} {sunk}");
    assert!(sunk > inside + 0.01, "no hole: {sunk} {inside}");
}

#[test]
fn a_mouth_goes_where_it_is_put() {
    let (_, field) = &mouths()[0];
    let head = &field.heads()[0];
    let spot = Vec3::new(0.1, -0.1, 0.75);
    let mouth = Mouth::default().through(spot);
    assert!(!mouth.is_on_jaw(spot + Vec3::Y * 0.03));
    assert!(mouth.is_on_jaw(spot - Vec3::Y * 0.03));
    assert!(mouth.turning(spot).y < 0.0);
    // Also one that points down already.
    let spot = Vec3::new(0.05, -0.3, 0.3);
    let under = mouths().pop().unwrap().0;
    let mouth = under.through(spot);
    assert!((mouth.line - 2.0).abs() < 0.4, "{}", mouth.line);
    assert!(mouth.from_lips(spot)[1].abs() < 0.02);
    assert!(head.mouth.is_some());
    // Without room for one there is none.
    let mut armature = neck();
    armature.head_mut("head").unwrap().mouth = Some(Mouth {
        corner: Mouth::NONE,
        ..Mouth::default()
    });
    assert!(armature.compile().unwrap().heads()[0].mouth.is_none());
}

#[test]
fn a_pose_opens_jaws_and_eyes() {
    let mut armature = neck();
    let mouth = Mouth {
        open: 0.1,
        ..Mouth::default()
    };
    armature.head_mut("head").unwrap().mouth = Some(mouth);
    let rest = armature.compile().unwrap();
    let cheek = rest.raycast(Vec3::new(1.0, 0.33, 0.2), -Vec3::X).unwrap();
    armature.add_eye(Eye::on("eye", &rest, cheek, 0.015).unwrap());
    let mut pose = Pose::default();
    pose.open("head", Some(0.8)).open("eye", Some(0.0));
    let posed = armature.compile_posed(&pose).unwrap();
    // It is the same as a head that is shaped that way.
    let mut shaped = armature.clone();
    shaped.head_mut("head").unwrap().mouth = Some(Mouth { open: 0.8, ..mouth });
    shaped.eye_mut("eye").unwrap().open = 0.0;
    let shaped = shaped.compile().unwrap();
    let points = || points(&posed.heads()[0]);
    for p in points() {
        assert!((posed.distance(p).value - shaped.distance(p).value).abs() < 1e-5);
    }
    // Back to rest.
    pose.open("head", None).open("eye", None);
    let back = armature.compile_posed(&pose).unwrap();
    let rest = armature.compile().unwrap();
    assert!(points().all(|p| back.distance(p).value == rest.distance(p).value));
    // Neither goes further than it can.
    pose.open("head", Some(9.0)).open("eye", Some(f32::NAN));
    let most = armature.compile_posed(&pose).unwrap();
    assert_eq!(most.heads()[0].mouth.unwrap().open, Mouth::WIDEST);
    let mut stopped = armature.clone();
    stopped.head_mut("head").unwrap().mouth = Some(Mouth { stop: 0.3, ..mouth });
    let stopped = stopped.compile_posed(&pose).unwrap();
    assert_eq!(stopped.heads()[0].mouth.unwrap().open, 0.3);
    assert_eq!(pose.opening("eye"), None);
    // What is gone is forgotten.
    pose.open("ghost", Some(1.0));
    assert_eq!(pose.carried(&armature, &armature).openings().len(), 1);
}

#[test]
fn clay_goes_along_with_the_jaw() {
    for open in [0.0, 0.3] {
        let mut armature = neck();
        let mouth = Mouth {
            open,
            teeth: 0,
            ..Mouth::default()
        };
        armature.head_mut("head").unwrap().mouth = Some(mouth);
        let mold = armature.compile().unwrap();
        let place = mold.heads()[0].posed;
        // On the side of the jaw when that is shut, and where that is at some opening.
        let turned = |q: Vec3, open: f32| {
            let from = Vec3::new(0.0, q.y + 0.05, q.z - 0.27);
            let to = Quat::from_rotation_x(open) * from;
            let q = Vec3::new(q.x, to.y - 0.05, to.z + 0.27);
            place.origin + place.turn * q * place.length
        };
        let on_skin = |open: f32| {
            let [from, to] = [1.0, 0.0].map(|x| turned(Vec3::new(x, -0.14, 0.7), open));
            (from, (to - from).normalize())
        };
        let (from, way) = on_skin(open);
        let spot = mold.raycast(from, way).unwrap();
        let mut clay = Clay::new(mold.clone());
        let mut lump = Scar::sculpting(Brush::Clay, 0.02, 1.0);
        lump.extend(clay.bind(spot));
        lump.extend(clay.bind(spot + place.turn * Vec3::Z * 0.004));
        clay.add(&[lump]);
        let clay = Arc::new(clay);
        let height = |field: &Field, open: f32| {
            let (from, way) = on_skin(open);
            let bare = field.raycast(from, way).unwrap();
            let mut field = field.clone();
            field.set_clay(Some(clay.clone()));
            field.raycast(from, way).unwrap().distance(bare)
        };
        let high = height(&mold, open);
        assert!(high > 0.001, "{high}");
        for wide in [0.0, 0.5, 1.0] {
            let mut pose = Pose::default();
            pose.open("head", Some(wide));
            let posed = armature.compile_posed(&pose).unwrap();
            let there = height(&posed, wide);
            assert!(
                (there - high).abs() < 0.15 * high,
                "{there} {high} at {wide}"
            );
        }
    }
}

#[test]
fn lips_and_teeth_change_where_they_are_pulled() {
    let mouth = Mouth::default();
    let bent = mouth.bent(0.4, 0.03, 0.05);
    let above = |mouth: &Mouth, ahead: f32| {
        let along = mouth.corner + ahead * (1.0 - mouth.corner);
        // The line of the mouth is almost level.
        mouth.from_lips(Vec3::Z * along)[1]
    };
    let moved = |ahead: f32| above(&mouth, ahead) - above(&bent, ahead);
    assert!((moved(0.4) - 0.03).abs() < 3e-3, "{}", moved(0.4));
    assert!(moved(0.0).abs() < 1e-3 && moved(0.9).abs() < 1e-3);

    let mut long = mouth;
    long.longer[1][3] = 2.0;
    let teeth = |mouth: Mouth| {
        let mut armature = neck();
        armature.head_mut("head").unwrap().mouth = Some(mouth);
        armature.compile().unwrap().heads()[0].teeth.clone()
    };
    for (a, b) in teeth(mouth).iter().zip(teeth(long)) {
        let by = (b.tip - b.root).length() / (a.tip - a.root).length();
        let is_it = b.is_lower && b.index == 3;
        assert_eq!(by > 1.3, is_it, "{by}");
    }
    // More teeth still have the long one in the same place.
    let more = long.with_teeth(17);
    assert_eq!(more.lengths()[1][6], 2.0);
    assert_eq!(more.lengths()[1][0], 1.0);
    // It comes back as it was, and so does the rest of them.
    assert_eq!(
        more.with_teeth(2).with_teeth(0).with_teeth(long.teeth),
        long
    );
    // Once one is shaped, those that there are now count.
    let shaped = more.with_longer(0, 2, 0.5);
    assert_eq!((shaped.shaped, shaped.longer[1][6]), (0, 2.0));
}

#[test]
fn lower_teeth_stand_outside_where_the_upper_lip_is_pinched() {
    let mouth = Mouth {
        fangs: 0.0,
        overbite: 1.0,
        ..Mouth::default()
    };
    // How far outside of the skin above the lips the tip of each lower tooth is.
    let outside = |map: Arc<HeadMap>, mouth: Mouth| -> Vec<(f32, f32)> {
        let lower = |tooth: &flesh_kernel::Tooth| tooth.is_lower;
        let mut armature = neck();
        let head = armature.head_mut("head").unwrap();
        (head.map, head.mouth) = (map.clone(), Some(mouth));
        let field = armature.compile().unwrap();
        let teeth = field.heads()[0].teeth.iter().filter(|tooth| lower(tooth));
        let by = |tip: Vec3| {
            let around = tip.x.atan2(tip.y) / std::f32::consts::PI;
            tip.truncate().length() - map.radius(tip.z, around)
        };
        teeth.map(|tooth| (tooth.tip.z, by(tooth.tip))).collect()
    };
    let map = deer_map();
    assert!(outside(map.clone(), mouth).iter().all(|(_, by)| *by < 0.0));
    // Interlocked, they come out without a pinch, further where the lower jaw is wide.
    let wide = (0..6).fold(map.clone(), |map, i| {
        map.pull(0.6 + 0.07 * i as f32, 0.7, 1.2, 0.07)
    });
    let crossed = Mouth {
        cross: 1.0,
        ..mouth
    };
    for map in [&map, &wide] {
        let teeth = outside(map.clone(), mouth);
        for (a, b) in teeth.iter().zip(outside(map.clone(), crossed)) {
            assert!(b.1 > a.1 + 0.003, "{a:?} and {b:?}");
        }
    }
    let out = |mouth: Mouth| {
        let teeth = outside(wide.clone(), mouth);
        teeth.iter().filter(|(_, by)| *by > 0.0).count()
    };
    assert!(out(mouth) == 0 && out(crossed) >= 2);
    // Short ones stay where they were, behind the lip.
    let short = Mouth {
        longer: [crossed.longer[0], [0.6; Mouth::MOST_TEETH]],
        ..crossed
    };
    assert_eq!(out(short), 0);
    let at = 0.72;
    let snout = map.pull(at, 0.5, 0.38, 0.07).pull(at, 0.7, 1.3, 0.07);
    let teeth = outside(snout, mouth);
    let mut near = teeth.iter().filter(|(z, _)| (z - at).abs() < 0.04);
    assert!(near.any(|(_, by)| *by > 0.0), "{teeth:?}");
    assert!(teeth.iter().any(|(_, by)| *by < 0.0), "{teeth:?}");
}

#[test]
fn an_eye_over_a_mouth_is_on_the_skin() {
    // The bone runs through the hollow there.
    let mut armature = neck();
    armature.head_mut("head").unwrap().mouth = Some(Mouth {
        hinge: Vec2::new(0.2, 0.0),
        line: 0.0,
        corner: 0.42,
        ..Mouth::default()
    });
    let bare = armature.compile().unwrap();
    armature.add_eye(Eye {
        home: "nose".into(),
        along: 0.55,
        toward: Vec3::new(0.7, 0.0, 0.7),
        open: 0.8,
        tilt: 0.0,
        ..Eye::on("eye", &bare, Vec3::new(0.03, 0.3, 0.2), 0.01).unwrap()
    });
    let flesh = armature.compile().unwrap();
    let eye = &flesh.eyes()[0];
    let out = eye.center + eye.turn * Vec3::Z * eye.size;
    let head = &flesh.heads()[0];
    // Past the skin there is nothing more of the head.
    let far = (0..20).map(|i| out + eye.turn * Vec3::Z * (0.002 + 0.002 * i as f32));
    assert!(far.clone().all(|p| head.distance(p).value > 0.0));
    assert!(head.from_mouth(eye.center) > 0.0);
}

/// A head that snarls with one lip, on the left only.
fn snarling() -> Armature {
    let mut armature = neck();
    armature.head_mut("head").unwrap().mouth = Some(Mouth {
        teeth: 8,
        ..Mouth::default()
    });
    armature.set_expression(Expression {
        name: "snarl".into(),
        openings: vec![("head".into(), 0.4), ("ghost".into(), 1.0)],
        bends: vec![("neck".into(), Quat::from_rotation_x(0.6))],
    });
    let rest = armature.compile().unwrap();
    let head = &rest.heads()[0];
    let hit = rest.raycast(head.posed.outside(Vec3::new(1.0, 0.0, 0.75)), -Vec3::X);
    armature.add_tug(Tug {
        name: "tug".into(),
        of: "snarl".into(),
        home: "nose".into(),
        along: 0.5,
        at: head.inside(hit.unwrap()) + 0.01 * Vec3::Y,
        reach: 0.2,
        pull: Vec3::new(0.0, 0.08, 0.0),
    });
    armature
}

#[test]
fn an_expression_opens_bends_and_pulls_as_far_as_it_is_there() {
    let armature = snarling();
    let mut pose = Pose::default();
    let open = |pose: &Pose| {
        let field = armature.compile_posed(pose).unwrap();
        field.heads()[0].mouth.unwrap().open
    };
    let rest = open(&pose);
    pose.express("snarl", 0.5);
    assert!(!pose.is_at_rest() && pose.expressed("snarl") == [0.5; 2]);
    assert!((open(&pose) - 0.5 * (rest + 0.4)).abs() < 1e-6);
    // It is added to what the pose does by itself.
    pose.open("head", Some(rest + 0.1));
    assert!((open(&pose) - (0.5 * (rest + 0.4) + 0.1)).abs() < 1e-6);
    let joint = armature.find("neck").unwrap();
    pose.bend(joint, Quat::from_rotation_x(0.2));
    let turned = armature.expressed(&pose).rotation(joint);
    assert!(turned.angle_between(Quat::from_rotation_x(0.5)) < 1e-3);
    // What the creature does not have does nothing.
    let mut other = Pose::default();
    other.express("smile", 1.0);
    let still = armature.compile_posed(&other).unwrap();
    let body = armature.compile().unwrap();
    let mut all = points(&body.heads()[0]);
    assert!(all.all(|p| still.distance(p).value == body.distance(p).value));
    assert!(pose.carried(&armature, &neck()).expressions().is_empty());
}

#[test]
fn a_lip_peels_off_the_other_and_leaves_the_teeth() {
    let mut armature = snarling();
    armature.set_expression(Expression {
        name: "snarl".into(),
        ..Expression::default()
    });
    let mut pose = Pose::default();
    pose.express("snarl", 1.0);
    let rest = armature.compile().unwrap();
    let snarl = armature.compile_posed(&pose).unwrap();
    let head = &rest.heads()[0];
    let lip = snarl.tugs()[0].lip.unwrap();
    assert!(!lip.is_lower);
    // Just above where the lips meet there is a gap now, on this side only.
    let at = armature.tugs()[0].at;
    let depth = |field: &Field, side: f32, y: f32| {
        let from = Vec3::new(side, at.y + y, at.z);
        let hit = field.raycast(head.posed.outside(from), -side.signum() * Vec3::X);
        hit.map_or(0.0, |hit| head.inside(hit).x.abs())
    };
    let bared = depth(&rest, 1.0, -0.06) - depth(&snarl, 1.0, -0.06);
    assert!(bared > 0.03, "{bared}");
    let other = (depth(&rest, -1.0, -0.06) - depth(&snarl, -1.0, -0.06)).abs();
    assert!(other < 1e-3, "{other}");
    // The lower lip and the teeth stay.
    for y in [-0.08, -0.1, -0.12] {
        let moved = (depth(&rest, 1.0, y) - depth(&snarl, 1.0, y)).abs();
        assert!(moved < 1e-3, "{y}: {moved}");
    }
    // None of it is there if only the right side snarls.
    pose.express_sides("snarl", [0.0, 1.0]);
    assert!(armature.compile_posed(&pose).unwrap().tugs().is_empty());
    for p in points(head) {
        let bite = |field: &Field| field.is_hard_at(p) && field.distance(p).value < 0.0;
        assert!(!bite(&rest) || snarl.distance(p).value < 0.0);
    }
}

#[test]
fn a_tug_goes_no_further_than_its_reach() {
    let armature = snarling();
    let mut pose = Pose::default();
    pose.express("snarl", 1.0);
    let field = armature.compile_posed(&pose).unwrap();
    let rest = armature.compile().unwrap();
    assert!(field.slope_bound() > rest.slope_bound());
    let tug = field.tugs()[0];
    let steps = 24;
    for i in 0..steps * steps * steps {
        let at = |n: i32| 2.4 * (n % steps) as f32 / steps as f32 - 1.2;
        let away = Vec3::new(at(i), at(i / steps), at(i / steps / steps));
        let p = tug.center + away * tug.reach;
        let from = field.untugged(p);
        if away.length() > 1.0 {
            assert_eq!(from, p);
        }
        assert!(from.distance(p) <= tug.pull.length() * 1.0001);
    }
}

#[test]
fn a_tug_follows_the_hand_on_an_open_jaw_and_on_a_bone() {
    let mut armature = neck();
    armature.head_mut("head").unwrap().mouth = Some(Mouth::default());
    let mut pose = Pose::default();
    pose.open("head", Some(0.5));
    pose.bend(armature.find("neck").unwrap(), Quat::from_rotation_z(0.4));
    let field = armature.compile_posed(&pose).unwrap();
    let head = &field.heads()[0];
    let from = |at: Vec3| {
        let way = head.posed.turn * Vec3::new(-at.x, -at.y, 0.0).normalize();
        field.raycast(head.posed.outside(at), way).unwrap()
    };
    // A brow, the chin on the jaw, and a neck that is not on the head.
    let places = [
        from(Vec3::new(0.3, 0.6, 0.5)),
        from(Vec3::new(0.2, -1.0, 0.6)),
    ];
    let by = head.posed.turn * Vec3::new(0.02, 0.03, 0.01) * head.posed.length;
    for p in places {
        let tug = Tug::on("tug", "snarl", &field, p).unwrap();
        let start = tug.center(&field).unwrap();
        assert!(start.distance(p) < 0.02 * head.posed.length, "{start} {p}");
        let mut body = armature.clone();
        body.set_expression(Expression {
            name: "snarl".into(),
            ..Expression::default()
        });
        let pulled = tug.pulled(&field, by).unwrap();
        assert!(pulled.meets(&tug, &field));
        body.add_tug(pulled);
        let mut pose = pose.clone();
        pose.shape(Some("snarl"));
        let there = body.compile_posed(&pose).unwrap();
        let center = there.tugs()[0].center;
        assert!(center.distance(start + by) < 1e-4, "{center} {start} {by}");
        assert_eq!(pose.opening("head"), Some(0.5));
        assert_eq!(there.heads()[0].mouth.unwrap().open, 0.5);
    }
}

#[test]
fn an_expression_keeps_its_hold_when_the_head_changes_shape() {
    let mut armature = neck();
    let mut head = armature.heads()[0].clone();
    head.mouth = Some(Mouth::default());
    *armature.head_mut(&head.name.clone()).unwrap() = head.clone();
    let before = armature.compile().unwrap();
    let field = &before;
    let place = field.heads()[0].posed;
    // On the cheek, and further out than anything gets.
    let aim = place.outside(Vec3::new(1.0, 0.25, 0.7));
    let way = (place.outside(Vec3::new(0.0, 0.0, 0.7)) - aim).normalize();
    let hit = field.raycast(aim, way).unwrap();
    let mut tug = Tug::on("tug1", "noseSneer", field, hit).unwrap();
    tug.pull = Vec3::Y * 0.05;
    let spot = field.heads()[0].spot(hit);

    let thinner = Head {
        map: head.map.pull(spot.along, spot.around, 0.6, 0.2),
        ..head.clone()
    };
    let longer = head.stretched(1, 0.3).unwrap();
    let shorter = head.stretched(0, -0.1).unwrap();
    let both = thinner.stretched(1, 0.3).unwrap();
    for to in [&head, &thinner, &longer, &shorter, &both] {
        *armature.head_mut(&head.name).unwrap() = to.clone();
        let field = armature.compile().unwrap();
        let now = field.heads()[0].posed;
        let moved = head
            .carried(to, 1.0, None, &tug)
            .settled(&field, &tug, &before);
        let moved = moved.unwrap();
        let center = moved.center(&field).unwrap();
        let off = field.distance(center).value.abs();
        assert!(off < 0.01 * now.length, "{off} of {}", now.length);
        let [was, is] = [tug.reach * place.length, moved.reach * now.length];
        assert!((was - is).abs() < 1e-3 * place.length, "{was} {is}");
        if to.map == head.map {
            assert!(center.distance(hit) < 1e-3 * now.length);
        }
    }
}

#[test]
fn no_tooth_comes_out_through_the_other_jaw() {
    let mut armature = neck();
    let mut head = armature.heads()[0].clone();
    // A chin that goes up under the fangs.
    head.map = head.map.pull(0.85, 0.9, 0.75, 0.15);
    for (fangs, long) in [(0.0, 0.05), (1.0, 0.05), (1.0, 0.09)] {
        for full in [0.0, 1.0] {
            head.mouth = Some(Mouth {
                fangs,
                long,
                full,
                teeth: 14,
                ..Mouth::default()
            });
            *armature.head_mut(&head.name).unwrap() = head.clone();
            let field = armature.compile().unwrap();
            let is_out = |q: Vec3| {
                let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
                q.x.hypot(q.y) > head.map.skin(q.z, around) + 0.002
            };
            for tooth in &field.heads()[0].teeth {
                // It is out from right beside the lips, or not at all.
                let on = (0..=20).map(|i| tooth.at(i as f32 / 20.0).0);
                let on: Vec<_> = on.collect();
                let out = on
                    .windows(2)
                    .filter(|two| !is_out(two[0]) && is_out(two[1]));
                let lips = head.mouth.unwrap();
                let deep = out.map(|two| lips.from_lips(two[0])[1].abs());
                let deep = deep.fold(0.0, f32::max);
                assert!(
                    deep < 0.032_f32.max(0.5 * tooth.root.distance(tooth.tip)),
                    "{fangs} {long} {full} {tooth:?} {deep}"
                );
            }
        }
    }
}

/// Exports open mouths while they make the skin, and a jaw that ends up inside of the chest
/// for that leaves torn skin behind.
#[test]
fn a_mouth_goes_ajar_only_as_far_as_the_chest_lets_it() {
    // How far the shape of the creature is from the one with its mouth fully ajar.
    let held_back = |thick: f32| {
        let joint = |y, z, radius| Joint::new(Vec3::new(0.0, y, z), radius, 0.02);
        let mut armature = Armature::new("chest", joint(0.0, 0.0, thick));
        let skull = joint(0.215, -0.02, thick.min(0.05));
        let skull = armature.grow(Armature::ROOT, "skull", skull, Bone::default());
        armature.grow(skull, "nose", joint(0.215, 0.23, 0.03), Bone::default());
        let mut head = neck().heads()[0].clone();
        head.mouth = Some(Mouth::default());
        armature.add_head(head);
        let field = armature.compile().unwrap();
        let [ajar, wide] = [
            field.with_mouths_ajar(0.1, 0.5),
            field.with_mouths_open(0.5),
        ];
        let below = (0..40).map(|i| Vec3::new(0.0, 0.215 - 0.005 * i as f32, 0.2));
        let apart = below.map(|p| (ajar.distance(p).value - wide.distance(p).value).abs());
        apart.fold(0.0, f32::max)
    };
    let [near, far] = [0.17, 0.02].map(held_back);
    assert!(near > 0.01, "{near}");
    assert!(far < 1e-6, "{far}");
}

#[test]
fn a_tooth_is_a_fang_or_a_peg_or_a_chisel() {
    let mut armature = neck();
    let mut head = armature.heads()[0].clone();
    // How far the front one goes from its axis halfway and near the tip, each time to the
    // side and to the front.
    let mut size = |blunt: f32, flat: f32| {
        head.mouth = Some(Mouth {
            blunt,
            flat,
            fangs: 0.0,
            ..Mouth::default()
        });
        *armature.head_mut(&head.name).unwrap() = head.clone();
        let field = armature.compile().unwrap();
        let head = &field.heads()[0];
        let teeth = head.teeth.iter().filter(|tooth| tooth.is_lower);
        let tooth = teeth.max_by_key(|tooth| tooth.index).unwrap();
        let axis = (tooth.tip - tooth.root).normalize();
        let sizes = [0.5, 0.97].map(|t| {
            let middle = tooth.at(t).0;
            [axis.cross(tooth.thin), tooth.thin]
                .map(|way| (tooth.surface(middle, way) - middle).length() / tooth.radius)
        });
        let end = tooth.surface(tooth.tip, axis).distance(tooth.root);
        (sizes, end)
    };
    let ([fang, tip], long) = size(0.0, 0.0);
    assert!(
        (fang[0] - fang[1]).abs() < 0.01 && tip[0] < 0.12,
        "{fang:?} {tip:?}"
    );
    let ([peg, tip], same) = size(1.0, 0.0);
    assert!(
        (peg[0] - peg[1]).abs() < 0.01 && tip[0] > 0.8,
        "{peg:?} {tip:?}"
    );
    assert!((same / long - 1.0).abs() < 0.1, "{long} {same}");
    let ([chisel, tip], _) = size(1.0, 1.0);
    assert!(
        chisel[0] > 0.85 && chisel[1] < 0.5 && tip[0] > 0.8,
        "{chisel:?} {tip:?}"
    );
}

/// Behind the lips of a head with gums, teeth stand in an arch and meet, and nothing shows.
#[test]
fn teeth_in_gums_stand_in_an_arch_and_meet_behind_shut_lips() {
    let mut armature = neck();
    let mouth = Mouth {
        teeth: 8,
        fangs: 0.0,
        long: 0.05,
        gums: 0.05,
        cheeks: 0.15,
        corner: 0.7,
        blunt: 1.0,
        flat: 1.0,
        ..Mouth::default()
    };
    armature.head_mut("head").unwrap().mouth = Some(mouth);
    let field = armature.compile().unwrap();
    let head = &field.heads()[0];
    let [wide, front, back] = head.mouth.unwrap().arch;
    assert!(wide > 0.03 && front > back + 0.1, "{wide} {front} {back}");
    let of = |is_lower: bool| {
        let jaw = head
            .teeth
            .iter()
            .filter(move |tooth| tooth.is_lower == is_lower);
        jaw.collect::<Vec<_>>()
    };
    for (upper, lower) in of(false).into_iter().zip(of(true)) {
        // One above the other, with their ends less than their own width apart.
        let apart = upper.tip.distance(lower.tip) / upper.radius;
        assert!(apart < 3.0, "{apart}: {upper:?} {lower:?}");
        assert!(upper.root.y > lower.root.y + 0.05);
    }
    // Nothing shows from the front.
    for i in 0..=40 {
        let from = Vec3::new(0.0, mouth.hinge.y - 0.05 + 0.0025 * i as f32, 2.0);
        let hit = field.raycast(head.posed.outside(from), head.posed.turn * Vec3::NEG_Z);
        let front = of(false)[mouth.teeth - 1].root.z;
        assert!(head.inside(hit.unwrap()).z > front + 0.015, "{from}");
    }
    // From the back to the front they get closer to the middle.
    let sides: Vec<_> = of(false).iter().map(|tooth| tooth.root.x).collect();
    assert!(sides.windows(2).all(|two| two[0] > two[1]), "{sides:?}");
}

/// A snout that was pulled out of a face can be pinched anywhere around its lips, and the
/// teeth in there keep skin over their sides.
#[test]
fn teeth_stay_inside_of_a_pinched_snout() {
    let mut face = face();
    face.mouth = Some(Mouth {
        teeth: 14,
        long: 0.042,
        fangs: 0.6,
        gums: 0.02,
        cheeks: 0.15,
        blunt: 0.0,
        flat: 0.0,
        thick: 1.0,
        ..face.mouth.unwrap()
    });
    let snout = face.pulled(0.39, 1.0, 2.0, 0.15);
    for along in [0.34, 0.44, 0.47] {
        for (around, by) in [(0.75, 0.6), (0.85, 0.75), (0.85, 0.6), (0.92, 0.6)] {
            let mut armature = neck();
            *armature.head_mut(&face.name).unwrap() = snout.pulled(along, around, by, 0.06);
            let field = armature.compile().unwrap();
            let head = &field.heads()[0];
            let skin = |q: Vec3| {
                let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
                q.x.hypot(q.y) - head.map.radius(q.z, around)
            };
            for tooth in &head.teeth {
                for i in 0..=16 {
                    let (middle, wide) = tooth.at(i as f32 / 16.0);
                    let step = |e: Vec3| (skin(middle + e * 2e-3) - skin(middle - e * 2e-3)) / 4e-3;
                    let slope = Vec3::new(step(Vec3::X), step(Vec3::Y), step(Vec3::Z));
                    let cover = -skin(middle) / slope.length().max(1.0) - wide;
                    assert!(cover > 0.0, "{along} {around} {by}: {cover} {tooth:?}");
                }
            }
        }
    }
}

#[test]
fn a_mouth_on_the_way_does_not_swallow_a_hole() {
    for (mouth, bare) in mouths() {
        let head = &bare.heads()[0];
        for z in [0.6, 0.75] {
            // Under the chin, on the other side of the mouth from the bone.
            let below = head.rest.outside(Vec3::new(0.0, -2.0, z));
            let up = head.rest.turn * Vec3::Y;
            let Some(hit) = bare.raycast(below, up) else {
                continue;
            };
            // Through a mouth this wide open the roof of it shows, and that is no skin.
            if bare.head_at(hit).is_none() || head.in_mouth(hit) > 0.0 {
                continue;
            }
            let eye = Eye::on("eye", &bare, hit, 0.004).unwrap();
            let mut armature = neck();
            armature.head_mut("head").unwrap().mouth = Some(mouth);
            armature.add_eye(eye);
            let field = armature.compile().unwrap();
            let center = field.eyes()[0].center;
            assert!(center.distance(hit) < 0.01, "{hit} {center} {mouth:?}");
        }
    }
}

/// On the upright mouth of a face as well as on a snout, teeth curve back into the throat.
#[test]
fn teeth_curve_into_the_throat_however_steep_the_mouth_is() {
    let mut armature = neck();
    for line in [0.0_f32, 1.2, 1.5] {
        armature.head_mut("head").unwrap().mouth = Some(Mouth {
            line,
            lean: 0.0,
            corner: 0.6,
            ..Mouth::default()
        });
        let field = armature.compile().unwrap();
        let back = Vec3::new(0.0, line.sin(), -line.cos());
        for tooth in &field.heads()[0].teeth {
            let [root, middle, tip] = [0.0, 0.5, 1.0].map(|t| tooth.at(t).0);
            let hollow = (root.midpoint(tip) - middle).normalize();
            assert!(hollow.dot(back) > 0.98, "{line} {hollow} {back} {tooth:?}");
        }
    }
}

/// The radius of a face that is as flat across the lips as people's are.
fn flat(along: f32, around: f32) -> f32 {
    const ROUND: f32 = 0.42;
    let beside = ((1.0 - around) * std::f32::consts::PI).min(0.9);
    let front = (0.5 - 0.6 * (along - 0.43).abs()) / beside.cos();
    ROUND + (front - ROUND) * (1.0 - (beside / 0.9).powi(4))
}

/// A flat face with a small mouth, and what else `change` does to that.
fn flat_face(change: impl Fn(Mouth) -> Mouth) -> Field {
    let mut face = face();
    face.map = HeadMap::around(flat, [0.03, 0.3]).unwrap();
    face.mouth = face.mouth.map(|mouth| {
        change(Mouth {
            corner: 0.83,
            line: 1.4,
            ..mouth
        })
    });
    let mut armature = neck();
    *armature.head_mut("head").unwrap() = face;
    armature.compile().unwrap()
}

#[test]
fn teeth_stand_in_round_rows_on_a_flat_face_that_says_nothing_about_gums() {
    for cheeks in [0.0, 0.1, 0.21] {
        let field = flat_face(|mouth| Mouth { cheeks, ..mouth });
        for is_lower in [false, true] {
            let teeth = field.heads()[0].teeth.iter();
            let row = teeth.filter(|tooth| tooth.is_lower == is_lower);
            let sides: Vec<f32> = row.map(|tooth| tooth.root.x).collect();
            let straight = 0.5 * (sides[0] + sides[7]);
            assert!(sides[4] > 1.2 * straight, "{cheeks}: {sides:?}");
        }
    }
}

#[test]
fn a_gullet_leaves_the_lips_of_a_flat_face() {
    let open = |gullet: f32| {
        flat_face(|mouth| Mouth {
            gullet,
            open: 0.5,
            cheeks: 0.21,
            tongue: 0.6,
            ..mouth
        })
    };
    let [plain, deep] = [0.0, 1.0].map(open);
    let [plain, deep_head] = [&plain.heads()[0], &deep.heads()[0]];
    assert!(deep_head.mouth.unwrap().gullet_wide > 0.01);
    // The upper lip, from the middle to beside the mouth. The lower one has moved.
    let mut lips = 0;
    for i in 0..4000 {
        let spread = |step: f64| (f64::from(i) * step).fract() as f32;
        let around = 1.0 - 0.15 * spread(0.8191725);
        let along = 0.4 + 0.2 * spread(0.6710436);
        let away = plain.map.radius(along, around) - 0.04 * spread(0.5497005);
        let (side, up) = (around * std::f32::consts::PI).sin_cos();
        let q = Vec3::new(side * away, up * away, along);
        let p = plain.posed.outside(q);
        let [before, after] = [plain, deep_head].map(|head| head.distance(p).value);
        if before < 0.0 && plain.mouth.unwrap().from_lips(q)[1] > 0.0 {
            lips += 1;
            assert!(after < 0.002, "{q}: {before} {after}");
        }
    }
    assert!(lips > 100, "{lips}");
}

#[test]
fn teeth_stay_behind_the_lips_of_a_flat_face_with_big_jowls() {
    for corner in [0.82, 0.83, 0.84] {
        let mut face = face();
        face.map = HeadMap::around(flat, [0.03, 0.3]).unwrap();
        let mouth = face.mouth.as_mut().unwrap();
        (mouth.corner, mouth.line, mouth.cheeks) = (corner, 1.4, 0.21);
        for from in [[0.4, 0.9], [0.43, 0.9], [0.43, 0.86], [0.46, 0.9]] {
            for (by, slide) in [
                (1.0, 0.0),
                (1.0, -0.03),
                (1.15, -0.04),
                (1.3, -0.03),
                (1.2, 0.0),
            ] {
                let (pulled, _) = face.flowed(from, by, [0.0, slide], 0.13);
                let mut armature = neck();
                *armature.head_mut(&face.name).unwrap() = pulled;
                let field = armature.compile().unwrap();
                let head = &field.heads()[0];
                assert_eq!(head.teeth.len(), 16);
                for tooth in &head.teeth {
                    for i in 0..=8 {
                        let (q, _) = tooth.at(i as f32 / 8.0);
                        let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
                        let deep = head.map.radius(q.z, around) - q.x.hypot(q.y);
                        let pull = format!("{corner} {from:?} {by} {slide}");
                        assert!(deep > 0.004, "{pull}: {deep} {tooth:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn flesh_rises_around_teeth_and_makes_way_for_those_of_the_other_jaw() {
    let body = |sockets: f32, open: f32| {
        let mut armature = neck();
        armature.head_mut("head").unwrap().mouth = Some(Mouth {
            sockets,
            open,
            overbite: 1.0,
            long: 0.07,
            thick: 1.8,
            teeth: 8,
            ..Mouth::default()
        });
        armature.compile().unwrap()
    };
    // How deep in the flesh the outer half of the teeth that hang outside is anywhere, and how
    // far out the skin at their roots is.
    let measure = |field: &Field| {
        let head = &field.heads()[0];
        let outside = head.teeth.iter().filter(|tooth| tooth.is_outside);
        let outside: Vec<_> = outside.collect();
        assert!(outside.len() > 4 && outside.iter().all(|tooth| !tooth.is_lower));
        let place = move |q: Vec3| head.posed.origin + head.posed.turn * (q * head.posed.length);
        let skin = |q: Vec3| field.bare_skin(place(q)) / head.posed.length;
        let tips = outside.iter().flat_map(|tooth| {
            (10..20).map(|i| skin(tooth.at(i as f32 / 20.0).0) - tooth.at(i as f32 / 20.0).1)
        });
        // How far out the skin next to the roots is.
        let out = outside.iter().flat_map(|tooth| {
            let way = head.posed.turn * -Vec3::X;
            let root = tooth.root;
            (0..12).map(move |i| {
                let from = place(root.with_x(1.0) + Vec3::Y * (0.003 * i as f32 - 0.006));
                1.0 - field.raycast(from, way).unwrap().distance(from) / head.posed.length
            })
        });
        let out: Vec<_> = out.collect();
        (tips.fold(f32::MAX, f32::min), out)
    };
    let [bare, socketed] = [0.0, 1.0].map(|sockets| measure(&body(sockets, 0.0)));
    assert!(bare.0 < -0.004, "teeth run into the other lip: {bare:?}");
    assert!(socketed.0 > -1e-3, "{socketed:?}");
    let rises = socketed.1.iter().zip(&bare.1).map(|(a, b)| a - b);
    let most = rises.fold(f32::MIN, f32::max);
    assert!(most > 0.003, "{most}");
    // In an open mouth nothing is in their way, so the lower jaw only swells a bit.
    let [bare, socketed] = [0.0, 1.0].map(|sockets| body(sockets, 0.7));
    let head = &bare.heads()[0];
    let mut looked = 0;
    for i in 0..40 {
        let q = Vec3::new(0.0, -1.0, 0.4 + 0.012 * i as f32);
        let from = head.posed.origin + head.posed.turn * (q * head.posed.length);
        let up = head.posed.turn * Vec3::Y;
        let hits = [&bare, &socketed].map(|field| field.raycast(from, up));
        if let [Some(a), Some(b)] = hits {
            looked += 1;
            assert!(a.distance(b) < 0.01 * head.posed.length, "{a} and {b}");
        }
    }
    assert!(looked > 10);
}

#[test]
fn thick_clay_on_the_lips_does_not_hang_between_open_jaws() {
    let mut armature = neck();
    armature.head_mut("head").unwrap().mouth = Some(Mouth {
        open: 0.8,
        ..Mouth::default()
    });
    let field = armature.compile().unwrap();
    let head = &field.heads()[0];
    let mouth = head.mouth.unwrap();
    // Halfway between the jaws, from side to side, in front of the corner.
    let mut nearest = f32::MAX;
    for i in 0..40 {
        let along = (mouth.corner - mouth.hinge.x) * (1.6 + 0.02 * i as f32);
        let way = Vec2::from_angle(mouth.line - 0.5 * mouth.open) * along;
        for side in -20..=20 {
            let q = Vec3::new(
                0.01 * side as f32,
                mouth.hinge.y + way.y,
                mouth.hinge.x + way.x,
            );
            let p = head.posed.origin + head.posed.turn * (q * head.posed.length);
            nearest = nearest.min(field.bare_skin(p) / head.posed.length);
        }
    }
    // Clay reaches as far as the skin counts as near.
    assert!(nearest > 0.035, "{nearest}");
}

#[test]
fn clay_stays_where_it_is_on_a_head_whose_neck_bends() {
    let armature = neck();
    let mold = armature.compile().unwrap();
    // At the back of the jaw, where the flesh of the neck is near.
    let on_skin = |field: &Field, along: f32| {
        let place = field.heads()[0].posed;
        let [from, to] = [0.8, 0.0].map(|x| {
            let q = Vec3::new(x, -0.05, along);
            place.origin + place.turn * q * place.length
        });
        (from, (to - from).normalize())
    };
    let mut clay = Clay::new(mold.clone());
    let mut lump = Scar::sculpting(Brush::Inflate, 0.02, 1.0);
    for along in [0.28, 0.3] {
        let (from, way) = on_skin(&mold, along);
        lump.extend(clay.bind(mold.raycast(from, way).unwrap()));
    }
    clay.add(&[lump]);
    let clay = Arc::new(clay);
    // How far it stands out at places along the head.
    let heights = |field: &Field| -> Vec<f32> {
        let mut covered = field.clone();
        covered.set_clay(Some(clay.clone()));
        let height = |i| {
            let (from, way) = on_skin(field, 0.22 + 0.01 * i as f32);
            let bare = field.raycast(from, way).unwrap();
            covered.raycast(from, way).unwrap().distance(bare)
        };
        (0..15).map(height).collect()
    };
    let rest = heights(&mold);
    let high = rest.iter().copied().fold(0.0, f32::max);
    assert!(high > 0.0015, "{rest:?}");
    for nod in [-0.6, 0.6] {
        let bent = heights(&on_a_neck(nod));
        let off = rest.iter().zip(&bent).map(|(a, b)| (a - b).abs());
        let off = off.fold(0.0, f32::max);
        assert!(off < 0.2 * high, "{off} of {high} at {nod}");
    }
}

#[test]
fn what_swells_the_lips_stays_out_of_the_mouth() {
    swells_only_the_lips(Scar::sculpting(Brush::Inflate, 0.05, 1.0));
}

#[test]
fn what_swells_the_lips_with_a_brush_of_its_own_stays_out_of_the_mouth() {
    let recipe = Recipe::new("swell", "rise = 0.2 * fade(away)", &[]).unwrap();
    swells_only_the_lips(Scar::own(recipe.into(), 0.05, 1.0));
}

fn swells_only_the_lips(mut lump: Scar) {
    let mut armature = neck();
    armature.head_mut("head").unwrap().mouth = Some(Mouth {
        teeth: 0,
        ..Mouth::default()
    });
    let mold = armature.compile().unwrap();
    let mouth = mold.heads()[0].mouth.unwrap();
    let place = mold.heads()[0].posed;
    let mut clay = Clay::new(mold.clone());
    let line = mouth.hinge.y + mouth.line.tan() * (0.75 - mouth.hinge.x);
    for along in [0.74, 0.76] {
        let [from, to] = [1.0, 0.0].map(|x| place.outside(Vec3::new(x, line - 0.02, along)));
        let spot = mold.raycast(from, (to - from).normalize()).unwrap();
        lump.extend(clay.bind(spot));
    }
    clay.add(&[lump]);
    let mut pose = Pose::default();
    pose.open("head", Some(0.6));
    let bare = armature.compile_posed(&pose).unwrap();
    let mut covered = bare.clone();
    covered.set_clay(Some(Arc::new(clay)));
    // Down onto the lower jaw from between the two, from the middle outward.
    let turn = Quat::from_rotation_x(0.6);
    let hinge = Vec3::new(0.0, mouth.hinge.y, mouth.hinge.x);
    let risen = |side: f32| {
        let from = hinge + turn * (Vec3::new(side, line + 0.1, 0.75) - hinge);
        let way = bare.heads()[0].posed.turn * (turn * -Vec3::Y);
        let from = bare.heads()[0].posed.outside(from);
        let [with, without] = [&covered, &bare].map(|field| field.raycast(from, way));
        Some(without?.distance(from) - with?.distance(from))
    };
    let risen: Vec<_> = (0..40).map_while(|i| risen(0.003 * i as f32)).collect();
    assert!(risen.len() > 5, "{risen:?}");
    // Nothing but the lip itself swells.
    let inner = &risen[..risen.len() * 3 / 4];
    assert!(inner.iter().all(|risen| risen.abs() < 5e-4), "{risen:?}");
    let most = risen.iter().copied().fold(0.0, f32::max);
    assert!(most > 0.002, "{risen:?}");
}

#[test]
fn flesh_around_a_tooth_goes_all_the_way_along_with_its_jaw() {
    let mut armature = neck();
    armature.head_mut("head").unwrap().mouth = Some(Mouth {
        open: 0.3,
        sockets: 1.0,
        long: 0.1,
        thick: 1.8,
        teeth: 8,
        ..Mouth::default()
    });
    let field = armature.compile().unwrap();
    let head = &field.heads()[0];
    let mouth = head.mouth.unwrap();
    let hinge = mouth.hinge();
    for tooth in &head.teeth {
        let along = tooth.tip - tooth.root;
        let side = along.any_orthonormal_vector();
        for i in 0..24 {
            let around = Quat::from_axis_angle(along.normalize(), i as f32) * side;
            let up = along * 0.16 * (i % 4) as f32 / 3.0;
            let q = tooth.root + up + around * 1.4 * tooth.radius;
            let (q, all) = match tooth.is_lower {
                true => (hinge + Quat::from_rotation_x(mouth.open) * (q - hinge), 1.0),
                false => (q, 0.0),
            };
            let share = head.jaw_share(head.posed.outside(q));
            assert!((share - all).abs() < 0.02, "{share} not {all} at {q}");
        }
    }
}

#[test]
fn an_eye_keeps_its_place_wherever_the_mouth_goes() {
    let eye_with = |mouth: Option<Mouth>| {
        let mut armature = neck();
        let bare = armature.compile().unwrap();
        armature.head_mut("head").unwrap().mouth = mouth;
        armature.add_eye(Eye {
            home: "nose".into(),
            along: 0.55,
            toward: Vec3::new(0.7, 0.0, 0.7),
            ..Eye::on("eye", &bare, Vec3::new(0.03, 0.3, 0.2), 0.01).unwrap()
        });
        armature.compile().unwrap().eyes()[0].center
    };
    let still = eye_with(None);
    for line in [-0.4, -0.2, 0.0, 0.2, 0.4] {
        for corner in [0.1, 0.2, 0.3, 0.4, 0.5] {
            let mouth = Mouth {
                line,
                corner,
                ..Mouth::default()
            };
            let moved = eye_with(Some(mouth)).distance(still);
            assert!(moved < 1e-4, "{moved} at {line} {corner}");
        }
    }
}
