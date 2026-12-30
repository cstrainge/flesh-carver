use flesh_kernel::{
    Armature, Between, Bone, Brush, Clay, CrossSection, Eye, Field, Joint, Part, Pose, Quat,
    Rooting, Scar, TaperedCapsule, Vec3,
};
use std::sync::Arc;

/// A flat limb along x, with its rim up.
fn blade() -> Field {
    let section = CrossSection {
        flatten: 0.75,
        ..Default::default()
    };
    let [from, to] = [-0.3, 0.3].map(|x| Vec3::new(x, 0.0, 0.0));
    let limb = TaperedCapsule::new(from, to, 0.1, 0.08, Vec3::Z, [section; 2]);
    Field::new(vec![Part {
        name: "blade".into(),
        rest: limb.clone(),
        posed: limb,
        softness: 0.0,
        detail: None,
        is_muscle: false,
        continues: false,
        is_secondary: false,
        rooting: Rooting::GoesOn,
    }])
}

/// A stroke along the rim, a little beside it.
fn along_rim(clay: &Clay, strength: f32) -> Scar {
    let mut stroke = Scar::sculpting(Brush::Edge, 0.03, strength);
    for i in 0..60 {
        let from = Vec3::new(-0.13 + i as f32 * 0.0045, 0.4, 0.006);
        let p = blade().raycast(from, -Vec3::Y).expect("it is below");
        stroke.extend(clay.bind(p));
    }
    stroke
}

/// Where the top of the rim is, and how thick it is a little below that.
fn rim(clay: &Clay) -> (f32, f32) {
    let mut body = blade();
    body.set_clay(Some(Arc::new(clay.clone())));
    let is_in = |y: f32, z: f32| body.distance(Vec3::new(0.0, y, z)).value < 0.0;
    let steps = |n: i32| (-n..n).map(|i| i as f32 * 0.0002);
    let top = steps(1000)
        .filter(|y| steps(200).any(|z| is_in(*y, z)))
        .fold(f32::MIN, f32::max);
    let thick = steps(200).filter(|z| is_in(top - 0.002, *z)).count();
    (top, thick as f32 * 0.0002)
}

#[test]
fn edge_makes_a_rim_keen_and_the_other_way_flat() {
    let bare = Clay::new(blade());
    let [mut keen, mut flat] = [bare.clone(), bare.clone()];
    keen.add(&[along_rim(&bare, 0.6)]);
    flat.add(&[along_rim(&bare, -0.6)]);
    let [bare, keen, flat] = [bare, keen, flat].map(|clay| rim(&clay));
    assert!(keen.1 < 0.6 * bare.1, "{keen:?} {bare:?}");
    assert!(keen.0 > bare.0 - 0.002, "{keen:?} {bare:?}");
    assert!(flat.0 < bare.0 - 0.002, "{flat:?} {bare:?}");
    assert!(flat.1 > 1.1 * bare.1, "{flat:?} {bare:?}");
}

#[test]
fn edge_is_the_same_whether_drawn_bit_by_bit_or_at_once() {
    let mut at_once = Clay::new(blade());
    let stroke = along_rim(&at_once, 0.6);
    let mut by_bits = at_once.clone();
    at_once.add(std::slice::from_ref(&stroke));
    by_bits.begin();
    let count = stroke.points().len();
    for i in (0..count).step_by(7) {
        by_bits.sculpt(&stroke, i..count.min(i + 7));
    }
    by_bits.finish(&[stroke]);
    assert_eq!(at_once.high(), by_bits.high());
    assert_eq!(at_once.depth(), by_bits.depth());
    assert_eq!(rim(&at_once), rim(&by_bits));
}

#[test]
fn a_brush_works_around_thin_spines_that_it_only_crosses() {
    let bone = |name: &str, from: Vec3, to: Vec3, radius: f32| {
        let limb = TaperedCapsule::new(
            from,
            to,
            radius,
            radius,
            Vec3::Z,
            [CrossSection::default(); 2],
        );
        Part {
            name: name.into(),
            rest: limb.clone(),
            posed: limb,
            softness: 0.002,
            detail: None,
            is_muscle: false,
            continues: false,
            is_secondary: false,
            rooting: Rooting::GoesOn,
        }
    };
    let mut parts = vec![bone("limb", Vec3::X * -0.3, Vec3::X * 0.3, 0.04)];
    for i in 0..5 {
        let from = Vec3::X * (0.05 * i as f32 - 0.1);
        parts.push(bone(
            &format!("spine{i}"),
            from,
            from + Vec3::Y * 0.09,
            0.004,
        ));
    }
    let body = Field::new(parts);
    for (brush, strength) in [
        (Brush::Edge, 0.8),
        (Brush::Edge, -0.8),
        (Brush::Clay, 0.8),
        (Brush::Clay, -0.8),
        (Brush::Crease, 0.8),
    ] {
        let mut clay = Clay::new(body.clone());
        let mut stroke = Scar::sculpting(brush, 0.015, strength);
        for i in 0..120 {
            // Over the spines too, as the pointer goes.
            let from = Vec3::new(-0.13 + i as f32 * 0.00225, 0.4, 0.001);
            // A ray that grazes the side of a spine may not get there.
            if let Some(p) = body.raycast(from, -Vec3::Y) {
                stroke.extend(clay.bind(p));
            }
        }
        clay.add(&[stroke]);
        assert!(!clay.is_bare());
        let mut worked = body.clone();
        worked.set_clay(Some(Arc::new(clay)));
        for i in 0..5 {
            // All the way out from inside the limb.
            for k in 0..60 {
                let p = Vec3::new(0.05 * i as f32 - 0.1, 0.0015 * k as f32, 0.0);
                let depth = worked.distance(p).value;
                assert!(depth < -0.003, "{brush:?} {strength} {p} {depth}");
            }
        }
        let between = Vec3::new(0.025, 0.4, 0.0);
        let [a, b] = [&body, &worked].map(|flesh| flesh.raycast(between, -Vec3::Y).unwrap());
        assert!(a.distance(b) > 5e-4, "{brush:?} {strength} does something");
    }
}

/// Two bones that meet at an angle, with a crease on the inside of it.
fn elbow() -> Field {
    let bone = |name: &str, from: Vec3, to: Vec3| {
        let shape = TaperedCapsule::new(from, to, 0.1, 0.1, Vec3::Z, [CrossSection::default(); 2]);
        Part {
            name: name.into(),
            rest: shape.clone(),
            posed: shape,
            softness: 0.001,
            detail: None,
            is_muscle: false,
            continues: false,
            is_secondary: false,
            rooting: Rooting::GoesOn,
        }
    };
    Field::new(vec![
        bone("a", Vec3::ZERO, Vec3::new(-0.4, 0.4, 0.0)),
        bone("b", Vec3::ZERO, Vec3::new(0.4, 0.4, 0.0)),
    ])
}

fn from_front(clay: &Clay, body: &Field, brush: Brush, width: f32, strength: f32) -> Scar {
    let mut stroke = Scar::sculpting(brush, width, strength);
    for i in -12..=12 {
        let from = Vec3::new(i as f32 * 0.15 * width, 0.0, 3.0);
        if let Some(p) = body.raycast(from, -Vec3::Z) {
            stroke.extend(clay.bind(p));
        }
    }
    stroke
}

fn wearing(body: &Field, clay: &Clay) -> Field {
    let mut body = body.clone();
    body.set_clay(Some(Arc::new(clay.clone())));
    body
}

#[test]
fn inflate_swells_evenly_and_sinks_as_far() {
    let body = elbow();
    let front = |body: &Field, x: f32| body.raycast(Vec3::new(x, 0.0, 3.0), -Vec3::Z).unwrap().z;
    for strength in [1.0, -1.0] {
        let mut clay = Clay::new(body.clone());
        clay.add(&[from_front(&clay, &body, Brush::Inflate, 0.05, strength)]);
        let swollen = wearing(&body, &clay);
        let lifts: Vec<f32> = (-4..=4)
            .map(|i| i as f32 * 0.005)
            .map(|x| (front(&swollen, x) - front(&body, x)) * strength)
            .collect();
        let [low, high] =
            [f32::min, f32::max].map(|pick| lifts.iter().copied().reduce(pick).unwrap());
        assert!(low > 0.2 * 0.05, "{lifts:?}");
        assert!(high < 1.25 * low, "{lifts:?}");
    }
}

#[test]
fn smooth_irons_a_crease_of_the_body() {
    let body = elbow();
    // How sharply the notch between the two bones turns.
    let notch = |body: &Field| {
        let top = |x: f32| body.raycast(Vec3::new(x, 3.0, 0.0), -Vec3::Y).unwrap().y;
        top(0.02) + top(-0.02) - 2.0 * top(0.0)
    };
    let mut clay = Clay::new(body.clone());
    let mut stroke = Scar::sculpting(Brush::Smooth, 0.08, 1.0);
    for i in -8..=8 {
        let from = Vec3::new(i as f32 * 0.012, 3.0, 0.0);
        stroke.extend(clay.bind(body.raycast(from, -Vec3::Y).unwrap()));
    }
    for _ in 0..4 {
        clay.add(std::slice::from_ref(&stroke));
    }
    let [before, after] = [notch(&body), notch(&wearing(&body, &clay))];
    assert!(after < 0.6 * before, "{before} {after}");
}

#[test]
fn packed_clay_comes_out_the_same() {
    let mut clay = Clay::new(blade());
    let strokes = vec![vec![along_rim(&clay, 0.6)], vec![along_rim(&clay, -0.3)]];
    for stroke in &strokes {
        clay.add(stroke);
    }
    // This leaves pages that no brick has.
    clay.begin();
    clay.sculpt(&strokes[0][0], 0..20);
    clay.take_back();
    let pack = |clay: &Clay| -> Vec<_> { (0..clay.pieces()).map(|i| clay.pack(i)).collect() };
    let pieces = pack(&clay);
    let get = |i: usize| pieces.get(i).cloned();
    let again = Clay::unpack(&blade(), &strokes, pieces.len(), get).expect("it fits");
    assert!(again.holds(&strokes) && again.is_on(&blade()));
    assert_eq!(again.pages().len(), clay.pages().len());
    let pages = again.pages().iter().zip(clay.pages());
    for (a, b) in pages.flat_map(|(a, b)| a.iter().zip(b.iter())) {
        assert!((a - b).abs() < 2e-6, "{a} {b}");
    }
    // Doing it over and over does not wear it out.
    assert!(pack(&again) == pieces);
    // A piece is missing, or cut short.
    let less = |i: usize| get(i).filter(|_| i != 1);
    assert!(Clay::unpack(&blade(), &strokes, pieces.len(), less).is_none());
    let short = |i: usize| get(i).map(|piece| piece[..piece.len() / 2].to_vec());
    assert!(Clay::unpack(&blade(), &strokes, pieces.len(), short).is_none());
}

/// How far out along y the skin is above the middle of the blade.
fn top(clay: &Clay) -> f32 {
    let mut body = blade();
    body.set_clay(Some(Arc::new(clay.clone())));
    let hit = body.raycast(Vec3::new(0.0, 5.0, 0.0), -Vec3::Y);
    hit.map_or(0.0, |p| p.y)
}

#[test]
fn clay_piles_up_as_high_as_one_likes() {
    let mut clay = Clay::new(blade());
    let (_, small, _) = clay.index();
    let mut strokes = Vec::new();
    for _ in 0..140 {
        // Each on top of the ones before it.
        let mut stroke = Scar::sculpting(Brush::Inflate, 0.12, 1.0);
        for x in [-0.01, 0.01, 0.02] {
            stroke.extend(clay.bind(Vec3::new(x, top(&clay), 0.0)));
        }
        clay.add(std::slice::from_ref(&stroke));
        strokes.push(vec![stroke]);
    }
    let (low, size, _) = clay.index();
    let far = low.y + size[1] as f32 * 8.0 * clay.voxel();
    assert!(size[1] > small[1], "{size:?}");
    let high = top(&clay);
    assert!(high > 0.65 && far > high, "{high} {far}");

    // It comes out of a pack the same, and can be taken back.
    let pieces: Vec<_> = (0..clay.pieces()).map(|i| clay.pack(i)).collect();
    let get = |i: usize| pieces.get(i).cloned();
    let again = Clay::unpack(&blade(), &strokes, pieces.len(), get).expect("it fits");
    assert!((top(&again) - high).abs() < 1e-4);
    clay.follow(&blade(), &strokes[..130]);
    let lower = top(&clay);
    assert!(lower < high - 0.02, "{lower} {high}");
    clay.follow(&blade(), &strokes);
    assert!((top(&clay) - high).abs() < 1e-4);
}

#[test]
fn pores_stay_sharp_when_they_are_moved_and_go_when_smoothed() {
    let mut clay = Clay::new(blade());
    let on = |clay: &Clay, x: f32| {
        let mut body = blade();
        body.set_clay(Some(Arc::new(clay.clone())));
        let from = Vec3::new(x, 5.0, 0.0);
        body.raycast(from, -Vec3::Y).expect("it is below")
    };
    let mut strokes = Vec::new();
    let mut add = |clay: &mut Clay, brush: Brush, width: f32, strength: f32, at: &[Vec3]| {
        let mut stroke = Scar::sculpting(brush, width, strength);
        for p in at {
            stroke.extend(clay.bind(*p));
        }
        clay.add(std::slice::from_ref(&stroke));
        strokes.push(vec![stroke]);
    };
    // How far it goes up and down between two places, next to a straight line.
    let rough = |clay: &Clay, from: f32| {
        let ys: Vec<f32> = (0..60)
            .map(|i| on(clay, from + i as f32 * 0.0002).y)
            .collect();
        let bend = |w: &[f32]| (w[0] + w[10] - 2.0 * w[5]).abs();
        ys.windows(11).map(bend).fold(0.0, f32::max)
    };
    let smooth = rough(&clay, -0.006);
    let width = 1.2 * clay.voxel();
    for x in [-0.003, 0.0, 0.003] {
        let p = on(&clay, x);
        add(&mut clay, Brush::Inflate, width, -1.0, &[p; 7]);
    }
    assert!(!clay.tables().is_empty());
    let pores = rough(&clay, -0.006);
    assert!(pores > 5.0 * smooth, "{pores} {smooth}");

    let p = on(&clay, 0.0);
    add(&mut clay, Brush::Move, 0.1, 1.0, &[p, p + Vec3::X * 0.02]);
    let moved = rough(&clay, 0.012);
    assert!(moved > 0.6 * pores, "{moved} {pores}");
    assert!(rough(&clay, -0.012) < 0.3 * pores);

    let pieces: Vec<_> = (0..clay.pieces()).map(|i| clay.pack(i)).collect();
    let packed = clay.clone();
    let p = on(&clay, 0.018);
    add(&mut clay, Brush::Smooth, 0.04, 1.0, &[p; 12]);
    let ironed = rough(&clay, 0.012);
    assert!(ironed < 0.3 * moved, "{ironed} {moved}");

    let get = |i: usize| pieces.get(i).cloned();
    let again = Clay::unpack(&blade(), &strokes[..4], pieces.len(), get).expect("it fits");
    assert_eq!(again.tables(), packed.tables());
    assert!((rough(&again, 0.012) - moved).abs() < 0.05 * moved);
    clay.follow(&blade(), &strokes[..4]);
    assert_eq!(rough(&clay, 0.012), moved);
}

/// Strokes of all sorts, all over a limb and on top of each other.
fn mess(count: usize) -> Vec<Vec<Scar>> {
    let clay = Clay::new(blade());
    let brushes = [
        Brush::Clay,
        Brush::Crease,
        Brush::Inflate,
        Brush::Smooth,
        Brush::Move,
        Brush::Edge,
    ];
    let stroke = |i: usize| {
        let spin = |step: f32| (i as f32 * step).sin();
        let brush = brushes[i % brushes.len()];
        let width = 0.012 + 0.008 * spin(2.3);
        let mut stroke = Scar::sculpting(brush, width, 0.7 * spin(1.1).signum());
        let from = Vec3::new(0.35 * spin(1.7), 0.4, 0.03 * spin(0.9));
        let p = blade().raycast(from, -Vec3::Y);
        let p = p.unwrap_or(Vec3::ZERO);
        let steps = if brush == Brush::Move { 2 } else { 9 };
        for k in 0..steps {
            let along = 0.2 * k as f32 * width * 9.0 / steps as f32;
            stroke.extend(clay.bind(p + Vec3::new(along, 0.0, 0.1 * along * spin(3.1))));
        }
        vec![stroke]
    };
    (0..count).map(stroke).collect()
}

#[test]
fn an_old_stroke_changes_as_if_it_had_always_been_so() {
    let strokes = mess(60);
    let mut clay = Clay::new(blade());
    clay.follow(&blade(), &strokes);
    let other = mess(75);
    let mut now = strokes.clone();
    let mut fewest = usize::MAX;
    let edits: [(usize, Option<usize>); 6] = [
        (3, Some(61)),
        (20, None),
        (27, Some(70)),
        (40, None),
        (0, Some(66)),
        (20, Some(20)),
    ];
    for (i, new) in edits {
        now[i] = new.map_or(Vec::new(), |new| other[new].clone());
        let behind = clay.is_behind(&blade(), &now).expect("it is known");
        fewest = fewest.min(behind);
        clay.follow(&blade(), &now);
        assert!(clay.holds(&now));
        assert_eq!(clay.is_behind(&blade(), &now), Some(0));
        let mut anew = Clay::new(blade());
        anew.follow(&blade(), &now);
        let [a, b] = [&clay, &anew].map(|clay| {
            let mut body = blade();
            body.set_clay(Some(Arc::new(clay.clone())));
            body
        });
        for k in 0..40_000 {
            let at = |step: f32| (k as f32 * step).fract() - 0.5;
            let p = Vec3::new(
                0.85 * at(0.618_034),
                0.3 * at(0.754_878),
                0.1 * at(0.569_84),
            );
            let [a, b] = [&a, &b].map(|body| body.distance(p).value);
            assert_eq!(a, b, "after changing {i}, at {p}");
        }
        assert!((clay.high() - anew.high()).abs() < 1e-6);
        assert!((clay.depth() - anew.depth()).abs() < 1e-6);
    }
    // Some of them were far from most others.
    assert!(fewest < 25, "{fewest}");
    // All of it can still be taken back.
    clay.follow(&blade(), &now[..1]);
    let mut anew = Clay::new(blade());
    anew.follow(&blade(), &now[..1]);
    assert_eq!(rim(&clay), rim(&anew));
}

#[test]
fn a_stroke_slides_around_a_limb_and_keeps_its_length() {
    let mut clay = Clay::new(blade());
    let mut stroke = Scar::sculpting(Brush::Clay, 0.02, 0.6);
    for i in 0..30 {
        let from = Vec3::new(-0.05 + 0.003 * i as f32, 0.0, 1.0);
        let p = blade().raycast(from, -Vec3::Z).expect("it is behind");
        stroke.extend(clay.bind(p));
    }
    clay.add(std::slice::from_ref(&stroke));
    let length = |scar: &Scar| -> f32 {
        let course = clay.course(scar);
        course.windows(2).map(|w| w[0].distance(w[1])).sum()
    };
    let from = clay.course(&stroke)[12];
    let rim = blade().raycast(Vec3::new(0.05, 1.0, 0.0), -Vec3::Y);
    let back = blade().raycast(Vec3::new(0.05, 0.01, -1.0), Vec3::Z);
    for to in [rim, back] {
        let to = to.expect("it is there");
        let moved = clay.slide(&stroke, from, to);
        let course = clay.course(&moved);
        assert_eq!(course.len(), 30);
        assert!(course[12].distance(to) < 1e-3, "{} {to}", course[12]);
        for q in &course {
            assert!(blade().distance(*q).value.abs() < 3e-3, "{q}");
        }
        assert!((length(&moved) - length(&stroke)).abs() < 0.1 * length(&stroke));
    }
    let wide = clay.resized(&stroke, 0.04);
    assert_eq!(wide.width(), 0.04);
    assert!(
        (14..=17).contains(&wide.points().len()),
        "{}",
        wide.points().len()
    );
    assert!((length(&wide) - length(&stroke)).abs() < 0.01);
}

/// The clay on a limb at many places.
fn heights(clay: &Clay) -> Vec<f32> {
    let mut body = blade();
    body.set_clay(Some(Arc::new(clay.clone())));
    let at = |k: usize, step: f32| (k as f32 * step).fract() - 0.5;
    (0..40_000)
        .map(|k| {
            let [x, y, z] = [0.618_034, 0.754_878, 0.569_84].map(|step| at(k, step));
            body.distance(Vec3::new(0.85 * x, 0.3 * y, 0.1 * z)).value
        })
        .collect()
}

fn furthest(a: &[f32], b: &[f32]) -> f32 {
    let gaps = a.iter().zip(b).map(|(a, b)| (a - b).abs());
    gaps.fold(0.0, f32::max)
}

/// Every third stroke is done this much. On the skin a slider has clay of its own instead, see
/// `Stack`, but on plates and in paint its strokes still come and go like this.
fn dosed(strokes: &[Vec<Scar>], dose: f32) -> Vec<Vec<Scar>> {
    let mut strokes = strokes.to_vec();
    for stroke in strokes.iter_mut().step_by(3) {
        for scar in stroke {
            scar.set_dose(dose);
        }
    }
    strokes
}

#[test]
fn strokes_of_a_slider_come_and_go_with_it() {
    let strokes = mess(24);
    let whole = dosed(&strokes, 1.0);
    let made = |strokes: &[Vec<Scar>]| {
        let mut clay = Clay::new(blade());
        clay.follow(&blade(), strokes);
        clay
    };
    let mut clay = made(&strokes);
    assert!(clay.holds(&whole));
    let mut without = strokes.clone();
    for stroke in without.iter_mut().step_by(3) {
        stroke.clear();
    }
    for dose in [0.4, -0.6, 0.0, 1.0] {
        let now = dosed(&strokes, dose);
        assert!(!clay.holds(&now));
        clay.follow(&blade(), &now);
        assert!(clay.holds(&now));
        assert_eq!(heights(&clay), heights(&made(&now)), "at {dose}");
        if dose == 0.0 {
            assert_eq!(heights(&clay), heights(&made(&without)));
        }
    }
    assert_eq!(heights(&clay), heights(&made(&strokes)));
}

#[test]
fn half_a_stroke_does_half_of_it() {
    let bare = heights(&Clay::new(blade()));
    for i in [0, 1, 2, 4, 5] {
        let whole = mess(6)[i].clone();
        let lift = |dose: f32| {
            let mut stroke = whole.clone();
            stroke[0].set_dose(dose);
            let mut clay = Clay::new(blade());
            clay.add(&stroke);
            clay
        };
        // Between the nodes, and where it is steep, it is not quite the same.
        let height = |clay: &Clay| clay.high() + clay.depth();
        let [half, all] = [0.5, 1.0].map(|dose| height(&lift(dose)));
        assert!((half - 0.5 * all).abs() < 0.2 * all, "{i}: {half} {all}");
        assert_eq!(heights(&lift(0.0)), bare);
    }
}

#[test]
fn a_mix_of_clay_is_right_where_it_was_made_and_goes_smoothly_between() {
    let strokes = mess(24);
    let mut clay = Clay::new(blade());
    clay.follow(&blade(), &dosed(&strokes, 0.3));
    let knots = [-1.0, 0.0, 1.0].map(|at| (at, dosed(&strokes, at)));
    let mut between = Between::new(&clay, &knots, &|| false).expect("nothing stops it");
    for (at, strokes) in &knots {
        let mut real = Clay::new(blade());
        real.follow(&blade(), strokes);
        let mixed = between.go_to(*at);
        assert_eq!(heights(&mixed), heights(&real), "at {at}");
        assert!(mixed.high() >= real.high() - 1e-6);
    }
    // Far from the skin, distances are only rough.
    let skin = blade();
    let near: Vec<bool> = heights(&Clay::new(skin))
        .iter()
        .map(|d| d.abs() < 0.003)
        .collect();
    let near_skin = |clay: &Clay| -> Vec<f32> {
        let all = heights(clay).into_iter().zip(&near);
        all.filter(|(_, near)| **near).map(|(d, _)| d).collect()
    };
    let all = furthest(
        &near_skin(&between.go_to(0.0)),
        &near_skin(&between.go_to(1.0)),
    );
    let mut last = near_skin(&between.go_to(-1.0));
    for i in -19..=20 {
        let next = near_skin(&between.go_to(i as f32 * 0.05));
        let gap = furthest(&last, &next);
        assert!(gap < 0.15 * all, "{i}: {gap} of {all}");
        last = next;
    }
    assert!(Between::new(&clay, &knots, &|| true).is_none());
}

#[test]
fn clay_does_not_fill_a_nostril() {
    let mut armature = Armature::new("chest", Joint::new(Vec3::ZERO, 0.1, 0.02));
    let along = Joint::new(Vec3::new(0.0, 0.3, 0.0), 0.1, 0.02);
    armature.grow(Armature::ROOT, "neck", along, Bone::default());
    let front = |body: &Field| {
        let from = Vec3::new(0.0, 0.15, 1.0);
        body.raycast(from, -Vec3::Z).unwrap()
    };
    let bare = armature.compile().unwrap();
    let mut hole = Eye::on("hole", &bare, front(&bare), 0.02).unwrap();
    (hole.has_ball, hole.open, hole.depth) = (false, 1.0, 1.5);
    armature.add_eye(hole);
    let body = armature.compile().unwrap();
    let mut clay = Clay::new(body.clone());
    let mut stroke = Scar::sculpting(Brush::Inflate, 0.05, 1.0);
    for i in -10..=10 {
        let from = Vec3::new(0.004 * i as f32, 0.15, 1.0);
        stroke.extend(clay.bind(bare.raycast(from, -Vec3::Z).unwrap()));
    }
    clay.add(&[stroke]);
    let sculpted = wearing(&body, &clay);
    assert!(front(&sculpted).z < front(&bare).z - 0.015);
    // It lies all around the hole.
    let beside = |body: &Field| {
        let from = Vec3::new(0.035, 0.15, 1.0);
        body.raycast(from, -Vec3::Z).unwrap().z
    };
    assert!(beside(&sculpted) > beside(&bare) + 0.005);
}

#[test]
fn a_sculpted_point_on_a_joint_keeps_its_shape_when_it_bends() {
    let joint = |x: f32| Joint::new(Vec3::new(x, 0.0, 0.0), 0.05, 0.03);
    let mut arm = Armature::new("shoulder", joint(-0.3));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.0), Bone::default());
    arm.grow(elbow, "wrist", joint(0.3), Bone::default());
    let body = arm.compile().unwrap();
    let mut clay = Clay::new(body.clone());
    for _ in 0..3 {
        let stroke = from_front(&clay, &body, Brush::Clay, 0.03, 1.0);
        clay.add(&[stroke]);
    }
    // How far it stands out over the outside of the bend, and how wide it is halfway up.
    let point = |angle: f32| {
        let mut pose = Pose::default();
        pose.bend(elbow, Quat::from_rotation_y(angle));
        let bent = arm.compile_posed(&pose).unwrap();
        let sculpted = wearing(&bent, &clay);
        let half = Quat::from_rotation_y(0.5 * angle);
        let high = |field: &Field, a: f32| {
            let way = half * Quat::from_rotation_y(a) * Vec3::Z;
            field.raycast(way, -way).map_or(0.0, Vec3::length)
        };
        let rise = |a: f32| high(&sculpted, a) - high(&bent, a);
        let turns = (-100..=100).map(|i| i as f32 * 0.01);
        let top = turns.clone().map(rise).fold(0.0, f32::max);
        let wide = turns.filter(|a| rise(*a) > 0.5 * top).count();
        (top, wide)
    };
    let still = point(0.0);
    assert!(still.0 > 0.005, "{still:?}");
    for angle in [0.6, 1.2, 2.0, 2.4] {
        let bent = point(angle);
        assert!(
            (bent.0 / still.0 - 1.0).abs() < 0.25,
            "{angle}: {bent:?} {still:?}"
        );
        let wider = bent.1 as f32 / still.1 as f32;
        assert!((0.6..1.7).contains(&wider), "{angle}: {bent:?} {still:?}");
    }
}

#[test]
fn clay_on_the_bone_that_makes_the_point_does_not_split_off() {
    let joint = |x: f32, z: f32, radius: f32| Joint::new(Vec3::new(x, 0.0, z), radius, 0.03);
    let mut arm = Armature::new("shoulder", joint(-0.3, 0.0, 0.05));
    let elbow = arm.grow(
        Armature::ROOT,
        "elbow",
        joint(0.0, 0.0, 0.05),
        Bone::default(),
    );
    let wrist = arm.grow(elbow, "wrist", joint(0.3, 0.0, 0.05), Bone::default());
    // A small bone that starts a little way down the forearm.
    let root = arm.sprout(
        elbow,
        Some((wrist, 0.06)),
        "point.0",
        joint(0.03, 0.02, 0.017),
    );
    arm.grow(root, "point.1", joint(-0.01, 0.07, 0.017), Bone::default());
    let body = arm.compile().unwrap();
    let mut clay = Clay::new(body.clone());
    for _ in 0..2 {
        let stroke = from_front(&clay, &body, Brush::Inflate, 0.05, 0.6);
        clay.add(&[stroke]);
    }
    clay.fill_in(&|| false);
    // How steeply it rises from one place to the next.
    let step = 0.002;
    let steps = |angle: f32| -> Vec<f32> {
        let mut pose = Pose::default();
        pose.bend(elbow, Quat::from_rotation_y(angle));
        let bent = arm.compile_posed(&pose).unwrap();
        let sculpted = wearing(&bent, &clay);
        let height = |p: Vec3| bent.distance(p).value - sculpted.distance(p).value;
        let half = Quat::from_rotation_y(0.5 * angle);
        let places = (-60..=60).flat_map(|a| (-40..=40).map(move |b| [a, b]));
        let steps = places.filter_map(|[a, b]| {
            let turn =
                Quat::from_rotation_y(a as f32 * 0.03) * Quat::from_rotation_x(b as f32 * 0.03);
            let way = half * turn * Vec3::Z;
            let p = bent.raycast(way, -way)?;
            let there = height(p);
            let beside = [Vec3::X, Vec3::Y, Vec3::Z].map(|to| height(p + to * step));
            Some(
                beside
                    .map(|h| (h - there).abs() / step)
                    .into_iter()
                    .fold(0.0, f32::max),
            )
        });
        steps.collect()
    };
    let still = steps(0.0).into_iter().fold(0.0, f32::max);
    assert!(still > 0.05, "{still}");
    // A few spots at the rim of the clay do get this steep, twice as much as any was at rest
    // while clay still ended in a cliff beside the small bone. Torn off, it was over 70.
    let steep = 3.3;
    let torn = [0.4, 0.9, 1.5, 2.0, 2.4].map(|angle| {
        let steps = steps(angle).into_iter();
        steps.filter(|step| *step > steep).count()
    });
    assert!(torn.iter().sum::<usize>() < 15, "{torn:?}");
}

#[test]
fn clay_over_a_thin_bone_beside_a_thick_one_stays_in_one_piece_when_the_finger_curls() {
    let joint = |x: f32, y: f32, radius: f32| Joint::new(Vec3::new(x, y, 0.0), radius, 0.02);
    let mut arm = Armature::new("elbow", joint(-0.3, 0.0, 0.04));
    let wrist = arm.grow(
        Armature::ROOT,
        "wrist",
        joint(0.0, 0.0, 0.04),
        Bone::default(),
    );
    let hand = arm.grow(wrist, "hand", joint(0.12, 0.0, 0.04), Bone::default());
    // It hangs on the middle of the hand, and starts out much thinner.
    let root = arm.sprout(wrist, Some((hand, 0.3)), "root", joint(0.04, 0.0, 0.004));
    let finger = joint(0.13, 0.05, 0.015);
    let finger = arm.grow(root, "finger", finger, Bone::default());
    arm.grow(finger, "tip", joint(0.18, 0.05, 0.012), Bone::default());
    let body = arm.compile().unwrap();
    let mut clay = Clay::new(body.clone());
    clay.add(&[from_front(&clay, &body, Brush::Clay, 0.05, 1.0)]);
    for angle in [-1.5, 1.5] {
        let mut pose = Pose::default();
        pose.bend(wrist, Quat::from_rotation_y(0.3 * angle));
        pose.bend(finger, Quat::from_rotation_y(angle));
        let bent = wearing(&arm.compile_posed(&pose).unwrap(), &clay);
        let coat = bent.coat().unwrap();
        let turn = Quat::from_rotation_y(0.3 * angle);
        for side in 0..6 {
            // Along the skin of the hand, from the wrist to the finger.
            let out = Quat::from_rotation_x(side as f32) * Vec3::Z;
            let places = (0..200).filter_map(|i| {
                let from = turn * (Vec3::new(0.0007 * i as f32, 0.02, 0.0) + out * 0.3);
                let p = bent.raycast(from, turn * -out)?;
                Some((p, coat.to_mold(p, bent.bare_skin(p))?))
            });
            let places: Vec<_> = places.collect();
            for pair in places.windows(2) {
                let [(a, was), (b, is)] = [pair[0], pair[1]];
                let went = a.distance(b);
                // The crook of the finger itself does fold.
                assert!(
                    is.x > 0.115 || went > 0.004 || was.distance(is) < 3.0 * went + 0.001,
                    "{angle} {side}: {was} to {is} over {went}"
                );
            }
        }
    }
}

/// Two round fingers along x, side by side.
fn fingers() -> Field {
    let finger = |name: &str, z: f32| {
        let [from, to] = [-0.3, 0.3].map(|x| Vec3::new(x, 0.0, z));
        let section = [CrossSection::default(); 2];
        let limb = TaperedCapsule::new(from, to, 0.1, 0.1, Vec3::Z, section);
        Part {
            name: name.into(),
            rest: limb.clone(),
            posed: limb,
            softness: 0.0,
            detail: None,
            is_muscle: false,
            continues: false,
            is_secondary: false,
            rooting: Rooting::GoesOn,
        }
    };
    Field::new(vec![finger("one", 0.0), finger("other", 0.23)])
}

/// How high the skin is across the top of the first finger, or the other one.
fn across(clay: &Clay, middle: f32) -> Vec<f32> {
    let mut body = fingers();
    body.set_clay(Some(Arc::new(clay.clone())));
    let height = |i: i32| {
        let from = Vec3::new(0.0, 0.5, middle + 0.01 * i as f32);
        body.raycast(from, -Vec3::Y).expect("it is below").y
    };
    (-4..=4).map(height).collect()
}

fn along_top(clay: &Clay, brush: Brush, width: f32, strength: f32) -> Scar {
    let mut stroke = Scar::sculpting(brush, width, strength);
    for i in 0..=30 {
        let from = Vec3::new(-0.15 + 0.01 * i as f32, 0.5, 0.0);
        let p = fingers().raycast(from, -Vec3::Y).expect("it is below");
        stroke.extend(clay.bind(p));
    }
    stroke
}

#[test]
fn flatten_makes_a_round_top_level_and_leaves_the_next_finger_alone() {
    let bare = Clay::new(fingers());
    let spread = |heights: &[f32]| heights[4] - heights[1].min(heights[7]);
    let round = across(&bare, 0.0);
    let mut last = round.clone();
    let mut clay = bare.clone();
    for _ in 0..3 {
        clay.add(&[along_top(&bare, Brush::Flat, 0.07, 0.6)]);
        let now = across(&clay, 0.0);
        assert!(spread(&now) < spread(&last), "{now:?} {last:?}");
        // It only takes away.
        assert!(now.iter().zip(&round).all(|(a, b)| *a < b + 5e-4));
        last = now;
    }
    assert!(spread(&last) < 0.4 * spread(&round), "{last:?} {round:?}");
    let [a, b] = [&bare, &clay].map(|clay| across(clay, 0.23));
    assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-4));
}

#[test]
fn fill_brings_a_groove_up_to_what_is_around_it() {
    let bare = Clay::new(fingers());
    let mut clay = bare.clone();
    clay.add(&[along_top(&bare, Brush::Crease, 0.04, 1.0)]);
    let groove = |clay: &Clay| {
        let heights = across(clay, 0.0);
        heights[3].min(heights[5]) - heights[4]
    };
    let deep = groove(&clay);
    assert!(deep > 0.003, "{deep}");
    for _ in 0..2 {
        clay.add(&[along_top(&bare, Brush::Flat, 0.05, -0.8)]);
    }
    let left = groove(&clay);
    assert!(left < 0.35 * deep, "{left} {deep}");
}

#[test]
fn pinch_makes_a_ridge_narrower_and_spread_makes_it_wider() {
    let bare = Clay::new(fingers());
    let mut clay = bare.clone();
    clay.add(&[along_top(&bare, Brush::Crease, 0.06, -1.0)]);
    // How far it is around the ridge where it is half as high, and how high it is.
    let ridge = |clay: &Clay| {
        let mut body = fingers();
        body.set_clay(Some(Arc::new(clay.clone())));
        let height = |i: i32| {
            let ray = Vec3::new(0.0, 0.5, 0.001 * i as f32);
            let [body, bare] = [&body, &fingers()].map(|body| body.raycast(ray, -Vec3::Y));
            body.unwrap().y - bare.unwrap().y
        };
        let heights: Vec<f32> = (-40..=40).map(height).collect();
        let top = heights[40];
        let wide = heights.iter().filter(|h| **h > 0.5 * top).count();
        (wide, top)
    };
    let (wide, top) = ridge(&clay);
    assert!(wide > 6 && top > 0.004, "{wide} {top}");
    for (strength, is_narrower) in [(1.0, true), (-1.0, false)] {
        let mut clay = clay.clone();
        clay.add(&[along_top(&bare, Brush::Pinch, 0.06, strength)]);
        let (now, high) = ridge(&clay);
        assert_eq!(now < wide, is_narrower, "{strength}: {wide} {now}");
        assert_ne!(now, wide);
        // It moves what is there, and neither adds nor takes much.
        assert!(
            (0.6..1.3).contains(&(high / top)),
            "{strength}: {top} {high}"
        );
        println!("{strength}: {wide} mm to {now}, {top} to {high}");
    }
}

#[test]
fn a_pen_that_presses_harder_leaves_more() {
    let limb = TaperedCapsule::new(
        -Vec3::X * 0.2,
        Vec3::X * 0.2,
        0.06,
        0.06,
        Vec3::Z,
        [CrossSection::ROUND; 2],
    );
    let body = Field::new(vec![Part {
        name: "limb".into(),
        rest: limb.clone(),
        posed: limb,
        softness: 0.0,
        detail: None,
        is_muscle: false,
        continues: false,
        is_secondary: false,
        rooting: Rooting::GoesOn,
    }]);
    // It hardly touches where it starts and presses fully where it ends.
    let stroke = |clay: &Clay, brush, press: &dyn Fn(f32) -> f32| {
        let mut stroke = Scar::sculpting(brush, 0.02, 0.8);
        for i in 0..=40 {
            let t = i as f32 / 40.0;
            let from = Vec3::new(-0.1 + 0.2 * t, 0.0, 1.0);
            let p = body.raycast(from, -Vec3::Z).expect("it is in the way");
            stroke.extend_pressed(clay.bind(p), press(t));
        }
        stroke
    };
    let height = |clay: &Clay, x: f32| {
        let mut body = body.clone();
        body.set_clay(Some(Arc::new(clay.clone())));
        let hit = body.raycast(Vec3::new(x, 0.0, 1.0), -Vec3::Z).unwrap();
        (hit.z - 0.06).abs()
    };
    for brush in [Brush::Clay, Brush::Inflate, Brush::Crease] {
        let sculpted = |press: &dyn Fn(f32) -> f32| {
            let mut clay = Clay::new(body.clone());
            let stroke = stroke(&clay, brush, press);
            clay.begin();
            clay.redo(std::slice::from_ref(&stroke));
            clay.finish(std::slice::from_ref(&stroke));
            [-0.08, -0.04, 0.0, 0.04, 0.08].map(|x| height(&clay, x))
        };
        let (full, harder) = (sculpted(&|_| 1.0), sculpted(&|t| t));
        println!("{brush:?} {full:?} {harder:?}");
        assert!(harder.is_sorted(), "{brush:?} {harder:?}");
        assert!(harder[0] < 0.35 * full[0], "{brush:?} {harder:?} {full:?}");
        assert!(harder[4] > 0.6 * full[4], "{brush:?} {harder:?} {full:?}");
        assert!(sculpted(&|_| 0.0)[2] < 0.05 * full[2], "{brush:?}");
    }

    // One that tapers is narrower at its light end too, also after it was made wider.
    let clay = Clay::new(body.clone());
    let tapered = stroke(&clay, Brush::Inflate, &|t| t).with_taper(true);
    let wider = clay.resized(&tapered, 0.03);
    assert!(wider.tapers() && wider.press(0) < 0.05);
    let count = wider.points().len();
    assert!(wider.press(count - 1) > 0.9, "{}", wider.press(count - 1));
    let sides = |scar: &Scar| {
        let mut clay = Clay::new(body.clone());
        clay.begin();
        clay.redo(std::slice::from_ref(scar));
        clay.finish(std::slice::from_ref(scar));
        let mut sculpted = body.clone();
        sculpted.set_clay(Some(Arc::new(clay)));
        // How far to the side of the stroke it reaches.
        [-0.06, 0.08].map(|x| {
            let is_changed = |y: &f32| {
                let ray = |body: &Field| body.raycast(Vec3::new(x, *y, 1.0), -Vec3::Z);
                (ray(&sculpted).unwrap().z - ray(&body).unwrap().z).abs() > 1e-4
            };
            let steps = (0..50).map(|i| 0.001 * i as f32);
            steps.filter(is_changed).fold(0.0, f32::max)
        })
    };
    for scar in [&tapered, &wider] {
        let [light, hard] = sides(scar);
        println!("{light} {hard}");
        assert!(light < 0.7 * hard && light > 0.0, "{light} {hard}");
    }

    // Whoever loses points keeps the others as they were pressed.
    let clay = Clay::new(body.clone());
    let stroke = stroke(&clay, Brush::Clay, &|t| t);
    let points = stroke.points().iter().cloned().enumerate();
    let half = stroke.with_each_point(points.map(|(i, p)| (i >= 20).then_some(p)));
    assert_eq!((half.press(0), half.press(20)), (0.5, 1.0));
    // One with fewer points along all of its way presses as hard on the way.
    let few = stroke.with_points(stroke.points()[..21].to_vec());
    assert!((few.press(10) - 0.5).abs() < 0.03 && few.press(20) == 1.0);
}

/// Whether a ray down through a place meets any flesh.
fn is_there(body: &Field, x: f32, y: f32) -> bool {
    body.raycast(Vec3::new(x, y, 1.0), -Vec3::Z).is_some()
}

fn limb([from, to]: [Vec3; 2], radius: f32) -> TaperedCapsule {
    TaperedCapsule::new(from, to, radius, radius, Vec3::Z, [Default::default(); 2])
}

#[test]
fn trim_slices_off_what_hangs_past_the_line() {
    // Two fingers next to each other, on a palm.
    for (radius, far) in [(0.012, 0.03), (0.05, 0.12)] {
        let finger = |y: f32| {
            let [from, to] = [Vec3::new(0.0, y, 0.0), Vec3::new(0.3, y, 0.0)];
            limb([from, to], radius)
        };
        let palm = limb([0.0, far].map(|y| Vec3::new(-0.1, y, 0.0)), 2.0 * radius);
        let arm = |y: f32| limb([-0.1, 0.0].map(|x| Vec3::new(x, y, 0.0)), radius);
        let limbs = [palm, arm(0.0), finger(0.0), arm(far), finger(far)];
        let parts = limbs.into_iter().enumerate().map(|(i, limb)| Part {
            rooting: Rooting::GoesOn,
            name: format!("limb.{i}").into(),
            rest: limb.clone(),
            posed: limb,
            softness: 0.0,
            detail: None,
            is_muscle: false,
            continues: false,
            is_secondary: false,
        });
        let body = Field::new(parts.collect());
        let clay = Clay::new(body.clone());
        let mut cut = Scar::sculpting(Brush::Trim, 2.0 * radius, 1.0);
        // Askew, as nobody draws a line straight across.
        for p in [
            Vec3::new(0.14, -radius, 0.0),
            Vec3::new(0.16, radius, 0.0),
            Vec3::new(0.15, 0.0, -radius),
            Vec3::new(0.25, 0.0, 0.0),
        ] {
            cut.extend(clay.bind(p));
        }
        assert!(cut.is_visible());
        let start = std::time::Instant::now();
        let mut clay = Clay::new(body.clone());
        clay.add(&[cut.clone()]);
        println!(
            "{:?}, {} pages, {} steep",
            start.elapsed(),
            clay.pages().len(),
            clay.slope()
        );
        let mut trimmed = body.clone();
        trimmed.set_clay(Some(Arc::new(clay.clone())));

        // Nothing is left of it, and the one next to it is as it was.
        for i in 0..200 {
            let x = -0.1 + 0.45 * i as f32 / 199.0;
            for side in [-0.8, -0.4, 0.0, 0.4, 0.8] {
                let y = side * radius;
                let line = 0.15 + 0.01 * side;
                if (x - line).abs() > 0.15 * radius {
                    let is_kept = is_there(&body, x, y) && x < line;
                    assert_eq!(is_there(&trimmed, x, y), is_kept, "{radius}: {x} {y}");
                }
                let ray = |body: &Field| body.raycast(Vec3::new(x, far + y, 1.0), -Vec3::Z);
                let [a, b] = [&body, &trimmed].map(ray);
                assert_eq!(a.is_some(), b.is_some(), "{radius}: {x} {y}");
                if let (Some(a), Some(b)) = (a, b) {
                    assert!(a.distance(b) < 2e-4, "{radius}: {x} {y}: {a} {b}");
                }
            }
        }
        // The cut is flat.
        let mut worst = 0.0f32;
        for i in 0..100 {
            let turn = i as f32 * 2.4;
            let away = 0.8 * radius * (i as f32 / 99.0).sqrt();
            let [y, z] = [away * turn.cos(), away * turn.sin()];
            let hit = trimmed.raycast(Vec3::new(0.5, y, z), -Vec3::X);
            let hit = hit.expect("the stump is there");
            worst = worst.max((hit.x - 0.15 - 0.01 * y / radius).abs());
        }
        println!("flat to {}", worst / radius);
        assert!(worst < 0.03 * radius, "{worst}");
        // It can be taken back.
        clay.follow(&body, &[]);
        let mut back = body.clone();
        back.set_clay(Some(Arc::new(clay)));
        assert!(is_there(&back, 0.25, 0.0));
    }
}

#[test]
fn a_scar_lies_on_top_of_clay_that_was_pulled_far() {
    // A thin blade next to it makes the slope bound of all of it steep.
    let thin = CrossSection {
        aspect: 12.0,
        flatten: 0.75,
        ..CrossSection::default()
    };
    let blade = |from, to| TaperedCapsule::new(from, to, 0.02, 0.02, Vec3::Z, [thin; 2]);
    let blade = blade(Vec3::new(0.0, -0.6, 0.0), Vec3::new(0.0, -1.0, 0.0));
    let mut parts = elbow().parts().to_vec();
    parts.push(Part {
        name: "c".into(),
        rest: blade.clone(),
        posed: blade,
        ..parts[0].clone()
    });
    let body = Field::new(parts);
    let mut clay = Clay::new(body.clone());
    for _ in 0..24 {
        let stroke = from_front(&clay, &body, Brush::Inflate, 0.03, 1.0);
        clay.add(&[stroke]);
    }
    for _ in 0..12 {
        let stroke = from_front(&clay, &body, Brush::Inflate, 0.006, 1.0);
        clay.add(&[stroke]);
    }
    let sculpted = wearing(&body, &clay);
    assert!(sculpted.slope_bound() > 3.0);
    let mut scar = Scar::new(0.01);
    for i in 0..20 {
        let from = Vec3::new(-0.05 + 0.005 * i as f32, 0.0, 1.0);
        scar.extend(clay.bind(body.raycast(from, Vec3::NEG_Z).unwrap()));
    }
    let strand = scar.strand(&sculpted);
    let away = strand.points().iter();
    let away = away.map(|at| sculpted.distance(at.position).value.abs());
    let most = away.fold(0.0, f32::max);
    assert!(!strand.points().is_empty() && most < 1e-4, "{most}");
}

#[test]
fn what_is_sculpted_in_the_crook_of_a_joint_shows_when_it_bends() {
    let joint = |x: f32| Joint::new(Vec3::X * x, 0.05, 0.02);
    let mut arm = Armature::new("shoulder", joint(0.0));
    let root = arm.find("shoulder").unwrap();
    let elbow = arm.grow(root, "elbow", joint(0.3), Bone::default());
    arm.grow(elbow, "wrist", joint(0.6), Bone::default());
    let mut clay = Clay::new(arm.compile().unwrap());
    let strokes = [-6, -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6].map(|side| {
        let around = Quat::from_rotation_x(0.25 * side as f32) * Vec3::Y * 0.05;
        let mut stroke = Scar::sculpting(Brush::Inflate, 0.03, 0.6);
        for i in 0..120 {
            stroke.extend(clay.bind(Vec3::X * (0.02 + 0.56 * i as f32 / 119.0) + around));
        }
        stroke
    });
    clay.add(&strokes);
    let clay = Arc::new(clay);
    // The thinnest the clay is anywhere in the crook.
    let thinnest = |bend: f32| {
        let mut pose = Pose::default();
        pose.bend(elbow, Quat::from_rotation_z(bend));
        let bare = arm.compile_posed(&pose).unwrap();
        let mut flesh = bare.clone();
        flesh.set_clay(Some(clay.clone()));
        let turn = Quat::from_rotation_z(0.5 * bend);
        let places = (-10..=10).flat_map(|z| (-12..=12).map(move |x| (x, z)));
        let thick = places.map(|(x, z)| {
            let from = turn * Vec3::new(0.004 * x as f32, 0.6, 0.0045 * z as f32);
            let skin = bare.raycast(Vec3::X * 0.3 + from, turn * -Vec3::Y);
            -flesh.distance(skin.expect("there is skin")).value
        });
        thick.fold(f32::INFINITY, f32::min)
    };
    let flat = thinnest(0.0);
    assert!(flat > 0.01, "nothing was sculpted: {flat}");
    for bend in [1.0, 1.7, 2.0, 2.2] {
        let left = thinnest(bend);
        assert!(
            left > 0.7 * flat,
            "bent by {bend}, {left} is left of {flat}"
        );
    }
}

#[test]
fn a_limb_the_clay_has_not_heard_of_gets_nothing_from_the_others() {
    let joint = |at: Vec3| Joint::new(at, 0.05, 0.02);
    let mut arm = Armature::new("shoulder", joint(Vec3::ZERO));
    arm.grow(
        Armature::ROOT,
        "wrist",
        joint(Vec3::X * 0.4),
        Bone::default(),
    );
    let mut clay = Clay::new(arm.compile().unwrap());
    // Thick all around the shoulder.
    for around in 0..13 {
        let out = Quat::from_rotation_x(0.5 * around as f32) * Vec3::Y * 0.05;
        let mut stroke = Scar::sculpting(Brush::Inflate, 0.03, 0.8);
        for i in 0..40 {
            stroke.extend(clay.bind(Vec3::X * (0.4 * i as f32 / 39.0) + out));
        }
        clay.add(&[stroke]);
    }
    let clay = Arc::new(clay);
    arm.grow(Armature::ROOT, "tip", joint(Vec3::Y * 1.0), Bone::default());
    let bare = arm.compile().unwrap();
    let mut flesh = bare.clone();
    flesh.set_clay(Some(clay));
    let near = flesh.distance(Vec3::new(0.2, 0.05, 0.0)).value;
    assert!(near < -0.003, "nothing was sculpted: {near}");
    for i in 0..=60 {
        let high = 0.4 + 0.01 * i as f32;
        for side in [Vec3::X, Vec3::NEG_X, Vec3::Z] {
            let skin = bare
                .raycast(Vec3::Y * high + side, -side)
                .expect("there is skin");
            let off = flesh.distance(skin).value;
            assert!(off.abs() < 1e-4, "{off} at {skin}");
        }
    }
}

/// A thin finger along x with a lump on top, on a body much bigger than that.
fn lumpy() -> Field {
    let part = |name: &str, capsule: TaperedCapsule, softness: f32| Part {
        name: name.into(),
        rest: capsule.clone(),
        posed: capsule,
        softness,
        detail: None,
        is_muscle: false,
        continues: false,
        is_secondary: false,
        rooting: Rooting::GoesOn,
    };
    let [far, from, to] = [-0.8, -0.05, 0.1].map(|x| Vec3::new(x, 0.0, 0.0));
    let lump = [
        Vec3::new(0.0, 0.012, 0.002),
        Vec3::new(0.022, 0.014, -0.001),
    ];
    Field::new(vec![
        part("arm", limb([far, from], 0.05), 0.0),
        part("finger", limb([from, to], 0.022), 0.01),
        part("lump", limb(lump, 0.017), 0.002),
    ])
}

/// How much the slope of the top of the finger changes at most from one half of a millimeter to
/// the next, and how much higher the lump is than the finger beside it.
fn bumps(clay: &Clay) -> (f32, f32) {
    let body = wearing(&lumpy(), clay);
    let mut worst: f32 = 0.0;
    let step = 0.0005;
    let height = |x: f32, z: f32| {
        let p = body.raycast(Vec3::new(x, 0.2, z), -Vec3::Y);
        p.expect("the finger is below").y
    };
    for row in -4..=4 {
        let z = row as f32 * 0.002;
        let line: Vec<_> = (0..80).map(|i| height(i as f32 * step - 0.01, z)).collect();
        for at in line.windows(3) {
            worst = worst.max((at[0] + at[2] - 2.0 * at[1]).abs() / step);
        }
    }
    (worst, height(0.011, 0.0) - height(0.06, 0.0))
}

fn rubbed(brush: Brush, width: f32, passes: usize) -> Clay {
    let mut clay = Clay::new(lumpy());
    for _ in 0..passes {
        for row in -3..=3 {
            let body = wearing(&lumpy(), &clay);
            let mut stroke = Scar::sculpting(brush, width, 0.5);
            for i in 0..40 {
                let from = Vec3::new(i as f32 * 0.002 - 0.02, 0.2, row as f32 * 0.005);
                let p = body.raycast(from, -Vec3::Y).expect("the finger is below");
                let q = body
                    .coat()
                    .and_then(|coat| coat.to_mold(p, body.bare_skin(p)));
                stroke.extend(clay.bind(q.unwrap_or(p)));
            }
            clay.add(&[stroke]);
        }
    }
    clay
}

#[test]
fn smooth_and_flatten_leave_no_grid_on_a_lumpy_finger() {
    let (sharp, before) = bumps(&Clay::new(lumpy()));
    for (brush, width) in [
        (Brush::Smooth, 0.012),
        (Brush::Smooth, 0.025),
        (Brush::Flat, 0.012),
        (Brush::Flat, 0.025),
    ] {
        let (worst, high) = bumps(&rubbed(brush, width, 2));
        assert!(worst < 0.4 * sharp, "{brush:?} {width}: {worst} {sharp}");
        if width > 0.02 {
            // The lump goes, and no dent comes instead.
            assert!(high > 0.0, "{brush:?}: {high}");
            assert!(high < 0.6 * before, "{brush:?}: {high} {before}");
        }
    }
}

#[test]
fn a_stroke_of_clay_shows_no_ribs_and_no_grid() {
    let bare = Clay::new(fingers());
    for (width, strength, most) in [
        (0.05, 0.6, [0.04, 0.2]),
        (0.09, 0.8, [0.03, 0.04]),
        (0.09, -0.8, [0.03, 0.01]),
    ] {
        let mut clay = bare.clone();
        clay.add(&[along_top(&bare, Brush::Clay, width, strength)]);
        let body = wearing(&fingers(), &clay);
        let step = 0.001;
        let height = |x: f32, z: f32| {
            let p = body.raycast(Vec3::new(x, 0.5, z), -Vec3::Y);
            let mut p = p.expect("the finger is below");
            // A ray stops a little before the skin, now more and now less.
            for _ in 0..8 {
                p.y -= body.distance(p).value;
            }
            p.y
        };
        let mut worst = [0.0_f32; 2];
        for row in 0..3 {
            // Along the middle, and across its sides.
            let ways: [&dyn Fn(i32) -> f32; 2] = [
                &|i| height(i as f32 * step - 0.05, row as f32 * 0.1 * width),
                &|i| height(row as f32 * 0.0137, i as f32 * step - 0.05),
            ];
            for (worst, way) in worst.iter_mut().zip(ways) {
                let line: Vec<_> = (0..100).map(way).collect();
                let bends = line
                    .windows(3)
                    .map(|at| (at[0] + at[2] - 2.0 * at[1]) / step)
                    .collect::<Vec<_>>();
                // How much it changes from one step to the next, not how round it is.
                for pair in bends.windows(2) {
                    *worst = worst.max((pair[1] - pair[0]).abs());
                }
            }
        }
        assert!(
            worst[0] < most[0] && worst[1] < most[1],
            "{width} {strength}: {worst:?}"
        );
    }
}

/// A round limb along x, thicker towards one side and as round as an arm.
fn round_limb() -> Field {
    let mut limb = Armature::new("near", Joint::new(Vec3::X * -0.2, 0.05, 0.06));
    let near = limb.find("near").unwrap();
    let far = Joint::new(Vec3::X * 0.4 + Vec3::Z * 0.03, 0.06, 0.05);
    limb.grow(near, "far", far, Bone::default());
    limb.compile().unwrap()
}

#[test]
fn dragged_flesh_shows_no_grid_once_the_hand_lets_go() {
    let bare = Clay::new(round_limb());
    let top = round_limb().raycast(Vec3::new(0.03, 0.4, 0.01), -Vec3::Y);
    let top = top.expect("the limb is below");
    for (brush, width, way, most) in [
        (Brush::Move, 0.05, Vec3::new(0.005, 0.02, 0.0), 0.035),
        (Brush::Tug, 0.05, Vec3::new(0.005, 0.02, 0.0), 0.015),
        (Brush::Swell, 0.05, Vec3::new(0.0, 0.03, 0.0), 0.008),
        (Brush::Twist, 0.05, Vec3::new(0.02, 0.01, 0.0), 0.05),
    ] {
        let mut stroke = Scar::sculpting(brush, width, 0.5);
        stroke.extend(bare.bind(top));
        stroke.extend(bare.bind(top + way));
        let step = 0.001;
        let worst = |clay: &Clay| {
            let body = wearing(&round_limb(), clay);
            let height = |x: f32, z: f32| {
                let mut p = body.raycast(Vec3::new(x, 0.5, z), -Vec3::Y).unwrap();
                for _ in 0..8 {
                    p.y -= body.distance(p).value;
                }
                p.y
            };
            let mut worst = 0.0_f32;
            for z in [-0.0131, 0.0, 0.0087] {
                let line: Vec<_> = (0..80).map(|i| height(i as f32 * step, z)).collect();
                let bends = line
                    .windows(3)
                    .map(|at| (at[0] + at[2] - 2.0 * at[1]) / step);
                let bends: Vec<_> = bends.collect();
                for pair in bends.windows(2) {
                    worst = worst.max((pair[1] - pair[0]).abs());
                }
            }
            worst
        };
        let mut clay = bare.clone();
        clay.begin();
        clay.sketch(std::slice::from_ref(&stroke));
        let sketch = worst(&clay);
        clay.redo(std::slice::from_ref(&stroke));
        clay.finish(std::slice::from_ref(&stroke));
        let done = worst(&clay);
        assert!(done < most, "{brush:?}: {sketch} as a sketch, {done} done");
    }
}

#[test]
fn edge_on_a_round_limb_stays_under_the_hand() {
    let bare = Clay::new(round_limb());
    for width in [0.03, 0.05] {
        let mut stroke = Scar::sculpting(Brush::Edge, width, 0.7);
        for i in 0..30 {
            let from = Vec3::new(-0.06 + i as f32 * 0.004, 0.4, 0.01);
            let p = round_limb().raycast(from, -Vec3::Y).expect("it is below");
            stroke.extend(bare.bind(p));
        }
        let mut clay = bare.clone();
        clay.add(&[stroke]);
        let body = wearing(&round_limb(), &clay);
        for x in [-0.04, -0.01, 0.02, 0.04] {
            // The edge is where the skin is furthest out.
            let height = |z: &f32| {
                let p = body.raycast(Vec3::new(x, 0.5, *z), -Vec3::Y);
                p.expect("the limb is below").y
            };
            let sides = (-60..60).map(|i| i as f32 * 0.0005);
            let top = sides.max_by(|a, b| height(a).total_cmp(&height(b)));
            let away = (top.unwrap() - 0.01).abs();
            assert!(away < 0.1 * width, "{width} {x}: {away}");
        }
    }
}

#[test]
fn smooth_takes_a_lump_off_a_limb_that_stays_as_thick() {
    let bare = Clay::new(round_limb());
    let top = |body: &Field, x: f32| {
        let p = body.raycast(Vec3::new(x, 0.4, 0.01), -Vec3::Y);
        p.expect("the limb is below")
    };
    let along = |body: &Field, clay: &Clay| {
        let mut stroke = Scar::sculpting(Brush::Smooth, 0.05, 0.5);
        for i in 0..30 {
            stroke.extend(clay.bind(top(body, -0.1 + i as f32 * 0.0075)));
        }
        stroke
    };
    for has_lump in [false, true] {
        let mut clay = bare.clone();
        if has_lump {
            let mut lump = Scar::sculpting(Brush::Clay, 0.02, 0.8);
            for _ in 0..3 {
                lump.extend(clay.bind(top(&round_limb(), 0.0)));
            }
            clay.add(&[lump]);
        }
        let height = |clay: &Clay| {
            let body = wearing(&round_limb(), clay);
            top(&body, 0.0).y - top(&round_limb(), 0.0).y
        };
        let before = height(&clay);
        for _ in 0..4 {
            let stroke = along(&wearing(&round_limb(), &clay), &clay);
            clay.add(&[stroke]);
        }
        let after = height(&clay);
        if has_lump {
            assert!(before > 0.003 && after < 0.3 * before, "{before} {after}");
        }
        assert!(after > -0.0008, "{before} {after}");
    }
}

#[test]
fn a_twist_resists_more_the_further_it_goes() {
    let width = 0.2;
    let far = |by: f32| Clay::resisted_twist(by * width, width) / width;
    // At first it follows the hand.
    assert!((far(0.05) - 0.05).abs() < 0.001);
    assert!(far(0.3) < 0.3 && far(0.6) > far(0.3));
    // A bit more than a quarter turn, at three radians for each width.
    assert!((1.55..=1.6001).contains(&(3.0 * far(5.0))));
    assert_eq!(far(-0.4), -far(0.4));
}

/// A limb along x that is much thicker at one end, which bulges beside a line along it.
fn bulging() -> Field {
    let part = |name: &str, from: f32, to: f32, radii: [f32; 2]| {
        let [from, to] = [from, to].map(|x| Vec3::new(x, 0.0, 0.0));
        let section = [CrossSection::default(); 2];
        let limb = TaperedCapsule::new(from, to, radii[0], radii[1], Vec3::Z, section);
        Part {
            name: name.into(),
            rest: limb.clone(),
            posed: limb,
            softness: 0.02,
            detail: None,
            is_muscle: false,
            continues: name == "thick",
            is_secondary: false,
            rooting: Rooting::GoesOn,
        }
    };
    Field::new(vec![
        part("thin", -0.3, 0.05, [0.08, 0.08]),
        part("thick", 0.05, 0.17, [0.08, 0.15]),
    ])
}

/// A trunk along x with a limb that grows out of its front half and points up.
fn limbed(radius: f32) -> Field {
    let part = |name: &str, from: Vec3, to: Vec3, radius: f32| {
        let section = [CrossSection::default(); 2];
        let limb = TaperedCapsule::new(from, to, radius, radius, Vec3::Z, section);
        Part {
            name: name.into(),
            rest: limb.clone(),
            posed: limb,
            softness: 0.02,
            detail: None,
            is_muscle: false,
            continues: false,
            is_secondary: false,
            rooting: Rooting::GoesOn,
        }
    };
    let root = Vec3::new(0.05, 0.06, 0.09);
    Field::new(vec![
        part("trunk", Vec3::X * -0.3, Vec3::X * 0.3, 0.12),
        part("limb", root, root + Vec3::Y * 0.3, radius),
    ])
}

/// Clay beside a limb ended in a cliff, even around an arm where it grows out of the chest.
#[test]
fn clay_slopes_down_to_a_limb_unless_it_is_from_before() {
    let width = 0.08;
    let draw = |radius: f32, eases: bool| {
        let body = limbed(radius);
        let bare = Clay::new(body.clone());
        let mut stroke = Scar::sculpting(Brush::Clay, width, 1.0);
        for i in 0..=20 {
            let from = Vec3::new(-0.15 + i as f32 * 0.01, 0.03, 1.0);
            stroke.extend(bare.bind(body.raycast(from, -Vec3::Z).unwrap()));
        }
        assert!(stroke.eases());
        let mut clay = bare.clone();
        clay.add(&[stroke.with_ease(eases)]);
        let worn = wearing(&body, &clay);
        let height = |x: f32, y: f32| {
            let front = |body: &Field| body.raycast(Vec3::new(x, y, 1.0), -Vec3::Z).unwrap().z;
            (front(&worn) - front(&body)) / width
        };
        let along: Vec<f32> = (0..200)
            .map(|i| height(-0.15 + i as f32 * 0.001, 0.03))
            .collect();
        let steepest = along.windows(2).map(|two| (two[1] - two[0]).abs());
        (
            steepest.fold(0.0, f32::max),
            height(0.05, 0.03),
            height(0.05, 0.08),
        )
    };
    // What it does to the skin beside a thick limb, and to one that is thin or not.
    let [new, before] = [true, false].map(|eases| draw(0.045, eases));
    assert!(new.0 < 0.01 && before.0 > 0.1, "{new:?} {before:?}");
    assert!(new.1 > 0.2 && new.2 > 0.05, "{new:?}");
    let thin = draw(0.02, true);
    assert!(thin.0 < 0.01 && thin.2 < 0.005, "{thin:?}");
}

#[test]
fn edge_leaves_what_bulges_beside_it_unless_it_is_from_before() {
    let body = bulging();
    let bare = Clay::new(body.clone());
    let width = 0.08;
    let mut stroke = Scar::sculpting(Brush::Edge, width, 0.5);
    for i in 0..=24 {
        let from = Vec3::new(-0.12 + i as f32 * 0.01, 0.0, 1.0);
        stroke.extend(bare.bind(body.raycast(from, -Vec3::Z).unwrap()));
    }
    assert!(stroke.spares());
    let heights = |spares: bool| {
        let mut clay = bare.clone();
        clay.add(&[stroke.with_spares(spares)]);
        let worn = wearing(&body, &clay);
        let change = |x: f32, y: f32| {
            let front = |body: &Field| body.raycast(Vec3::new(x, y, 1.0), -Vec3::Z).unwrap().z;
            (front(&worn) - front(&body)) / width
        };
        let places = (0..=36).map(|i| -0.18 + i as f32 * 0.01);
        let lowest = places
            .flat_map(|x| [-0.7, -0.5, -0.35, 0.35, 0.5, 0.7].map(|y| change(x, y * width)))
            .fold(f32::INFINITY, f32::min);
        (change(-0.05, 0.0), lowest)
    };
    let [new, before] = [true, false].map(heights);
    assert!(new.1 > -0.03 && before.1 < -0.04, "{new:?} {before:?}");
    // The edge itself is just as high.
    assert!(
        new.0 > 0.05 && (new.0 - before.0).abs() < 0.005,
        "{new:?} {before:?}"
    );
}

#[test]
fn skin_that_a_leg_covered_comes_out_smooth_when_the_leg_moves_away() {
    let joint = |at: [f32; 3], radius: f32| Joint::new(Vec3::from(at), radius, 0.03);
    let mut body = Armature::new("rump", joint([-0.3, 0.0, 0.0], 0.1));
    let chest = joint([0.3, 0.0, 0.0], 0.1);
    let chest = body.grow(Armature::ROOT, "chest", chest, Bone::default());
    let hip = joint([0.0, 0.0, 0.07], 0.05);
    let hip = body.sprout(Armature::ROOT, Some((chest, 0.5)), "hip", hip);
    let foot = joint([0.2, 0.0, 0.1], 0.04);
    body.grow(hip, "foot", foot, Bone::default());
    let mold = body.compile().unwrap();
    let mut clay = Clay::new(mold.clone());
    // Over the leg and down to the flank on both sides, and a groove beside it.
    for (brush, x) in [
        (Brush::Clay, 0.08),
        (Brush::Crease, 0.12),
        (Brush::Clay, 0.16),
    ] {
        let mut stroke = Scar::sculpting(brush, 0.02, 1.0);
        for i in -20..=20 {
            let from = Vec3::new(x, 0.005 * i as f32, 1.0);
            stroke.extend(clay.bind(mold.raycast(from, -Vec3::Z).unwrap()));
        }
        clay.add(&[stroke]);
    }
    let mut pose = Pose::default();
    pose.bend(hip, Quat::from_rotation_z(1.7));
    let posed = body.compile_posed(&pose).unwrap();
    let worn = wearing(&posed, &clay);
    // How much higher or lower the clay is than halfway between its neighbors.
    let mut worst = (0.0, Vec3::ZERO);
    for row in -6..=6 {
        let heights = (0..240).filter_map(|i| {
            let from = Vec3::new(0.07 + 0.0005 * i as f32, 0.004 * row as f32, 1.0);
            let p = posed.raycast(from, -Vec3::Z)?;
            Some((p, worn.bare_skin(p) - worn.distance(p).value))
        });
        for three in heights.collect::<Vec<_>>().windows(3) {
            let kink = (three[1].1 - 0.5 * (three[0].1 + three[2].1)).abs();
            if kink > worst.0 {
                worst = (kink, three[1].0);
            }
        }
    }
    assert!(worst.0 < 0.0002, "{worst:?}");
    // And a brush can tell where that is.
    let is_lost = |y: f32| {
        let from = Vec3::new(0.12, y, 1.0);
        let p = posed.raycast(from, -Vec3::Z).unwrap();
        worn.coat().unwrap().is_lost(p, worn.bare_skin(p))
    };
    assert!(is_lost(0.0) && !is_lost(-0.08));
}

#[test]
fn two_looks_are_enough_for_a_point_of_smooth() {
    let mut clay = Clay::new(lumpy());
    let mut stroke = Scar::sculpting(Brush::Smooth, 0.04, 0.6);
    for i in 0..4 {
        let from = Vec3::new(0.005 * i as f32, 0.0, 1.0);
        let p = lumpy().raycast(from, -Vec3::Z).expect("it is below");
        stroke.extend(clay.bind(p));
    }
    // First the coarse grid, and then the fine one, which goes by that.
    for look in 0..2 {
        let survey = clay.survey_for(&stroke, 0);
        let survey = survey.unwrap_or_else(|| panic!("nothing to do in look {look}"));
        assert!(clay.learn(&survey.run()));
    }
    assert!(clay.survey_for(&stroke, 0).is_none());
}
