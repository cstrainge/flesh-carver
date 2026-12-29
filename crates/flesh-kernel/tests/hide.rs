use std::sync::Arc;

use flesh_kernel::{
    Armature, Bone, Brush, Clay, Eye, Field, Grain, Head, Hide, Joint, JointId, Mask, Mouth, Pelt,
    Pose, Quat, Scar, Tile, Vec3,
};

fn joint(x: f32, y: f32, z: f32, radius: f32) -> Joint {
    Joint::new(Vec3::new(x, y, z), radius, 0.03)
}

/// A body along z with a leg.
fn beast() -> (Armature, JointId) {
    let mut armature = Armature::new("body.0", joint(0.0, 0.5, -0.4, 0.1));
    let root = Armature::ROOT;
    let chest = armature.grow(root, "body.1", joint(0.0, 0.5, 0.0, 0.12), Bone::default());
    armature.grow(chest, "body.2", joint(0.0, 0.5, 0.4, 0.08), Bone::default());
    let knee = armature.grow(
        chest,
        "leg.1",
        joint(0.15, 0.25, 0.0, 0.05),
        Bone::default(),
    );
    armature.grow(knee, "leg.2", joint(0.15, 0.0, 0.0, 0.04), Bone::default());
    (armature, knee)
}

fn hide(size: f32) -> Hide {
    let grain = Grain {
        size,
        ..Grain::default()
    };
    Hide {
        zones: [grain; 3],
        ..Hide::default()
    }
}

/// Points all over the skin.
fn skin(field: &Field) -> Vec<Vec3> {
    let (middle, radius) = field.bounding_sphere();
    let rays = (0..4000).filter_map(|i| {
        let turn = i as f32;
        let y = 1.0 - (turn + 0.5) / 2000.0;
        let (sin, cos) = (turn * 2.399_963).sin_cos();
        let out =
            Vec3::new(sin, y, cos) * Vec3::new((1.0 - y * y).sqrt(), 1.0, (1.0 - y * y).sqrt());
        field.raycast(middle + out * 2.0 * radius, -out)
    });
    rays.collect()
}

#[test]
fn pieces_cover_all_of_the_skin_and_stay_on_it_when_it_bends() {
    let (armature, knee) = beast();
    let rest = armature.compile().unwrap();
    let pelt = Pelt::lay(&rest, &[hide(0.03)]).unwrap();
    assert!(pelt.count() > 300, "{} pieces", pelt.count());
    let mut bent = Pose::default();
    bent.bend(knee, Quat::from_rotation_x(0.9));
    let chest = armature.find("body.1").unwrap();
    bent.bend(chest, Quat::from_rotation_y(0.4));
    for (pose, most_bare) in [(Pose::default(), 0.0), (bent, 0.01)] {
        let bare = armature.compile_posed(&pose).unwrap();
        let points = skin(&bare);
        assert!(points.len() > 500);
        let mut dressed = bare.clone();
        dressed.set_hide(Some(&pelt));
        let hide = dressed.hide().unwrap();
        let away = hide
            .tiles()
            .iter()
            .map(|tile| bare.bare_skin(tile.at).abs());
        let away: Vec<f32> = away.collect();
        let lost = away.iter().filter(|away| **away > 0.004).count();
        assert!(lost * 50 <= away.len(), "{lost} pieces hang off the skin");
        // Down in the crook of a joint, the skin that a piece lay on is gone.
        let furthest = away.iter().copied().fold(0.0, f32::max);
        assert!(furthest < 0.01, "a piece hangs {furthest} from the skin");
        let uncovered = points.iter().filter(|p| {
            let near = |tile: &&flesh_kernel::Tile| tile.at.distance(**p) < 0.03;
            hide.tiles().iter().find(near).is_none()
        });
        let share = uncovered.count() as f32 / points.len() as f32;
        assert!(share <= most_bare, "{share} of the skin is bare");
    }
}

#[test]
fn only_the_limbs_that_are_named_wear_it() {
    let (armature, _) = beast();
    let rest = armature.compile().unwrap();
    let mut on_leg = hide(0.03);
    on_leg.on = vec!["leg".into()];
    let pelt = Pelt::lay(&rest, &[on_leg.clone()]).unwrap();
    let mut dressed = rest.clone();
    dressed.set_hide(Some(&pelt));
    let back = rest.raycast(Vec3::new(0.0, 1.0, -0.3), -Vec3::Y).unwrap();
    assert_eq!(dressed.worn(back).unwrap().cover, 0.0);
    let shin = rest.raycast(Vec3::new(1.0, 0.1, 0.0), -Vec3::X).unwrap();
    assert_eq!(dressed.worn(shin).unwrap().cover, 1.0);

    // All that is left wears what is on no limb by name.
    let mut other = hide(0.05);
    other.name = "other".into();
    other
        .zones
        .iter_mut()
        .for_each(|grain| grain.color = Vec3::X);
    let pelt = Pelt::lay(&rest, &[on_leg, other]).unwrap();
    dressed.set_hide(Some(&pelt));
    let red = |p: Vec3| dressed.worn(p).unwrap().color;
    assert!(red(back).y == 0.0 && red(shin).y > 0.0);

    let nothing = Hide {
        zones: [Grain {
            size: 0.0,
            ..Grain::default()
        }; 3],
        ..Hide::default()
    };
    assert!(Pelt::lay(&rest, &[nothing]).is_none());
}

#[test]
fn rays_do_not_step_through_it() {
    let (armature, _) = beast();
    let rest = armature.compile().unwrap();
    let mut spiky = hide(0.04);
    for grain in &mut spiky.zones {
        (grain.relief, grain.ridge, grain.gap) = (0.6, 2.0, 0.1);
        (grain.lean, grain.rough) = (0.8, 1.0);
    }
    let mut dressed = rest.clone();
    dressed.set_hide(Some(&Pelt::lay(&rest, &[spiky]).unwrap()));
    let bound = dressed.slope_bound();
    let mut steepest: f32 = 0.0;
    for p in skin(&rest) {
        for way in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE.normalize()] {
            let [a, b] = [-2e-4, 2e-4].map(|t| dressed.distance(p + way * t).value);
            steepest = steepest.max((a - b).abs() / 4e-4);
        }
    }
    assert!(steepest <= 1.05 * bound, "{steepest} is over {bound}");
}

#[test]
fn both_sides_wear_the_same() {
    let mut armature = beast().0;
    let chest = armature.find("body.1").unwrap();
    armature.grow(
        chest,
        "arm_left.1",
        joint(0.3, 0.5, 0.0, 0.04),
        Bone::default(),
    );
    armature.grow(
        chest,
        "arm_right.1",
        joint(-0.3, 0.5, 0.0, 0.04),
        Bone::default(),
    );
    let mut rest = armature.compile().unwrap();
    rest.set_hide(Some(&Pelt::lay(&rest, &[hide(0.02)]).unwrap()));
    let tiles = rest.hide().unwrap().tiles();
    let out = |side: f32| {
        tiles
            .iter()
            .filter(move |tile| tile.at.x * side > 0.18 && tile.at.y > 0.4)
    };
    let (left, right) = (out(1.0).count(), out(-1.0).count());
    assert!(
        left > 20 && left.abs_diff(right) * 10 < left,
        "{left} {right}"
    );
}

#[test]
fn a_head_is_covered_even_if_its_bone_lies_in_an_open_mouth() {
    let joint = |z: f32, radius| Joint::new(Vec3::new(0.0, 0.0, z), radius, 0.02);
    let mut beast = Armature::new("neck", joint(0.0, 0.05));
    beast.grow(Armature::ROOT, "nose", joint(0.4, 0.004), Bone::default());
    let mouth = Mouth {
        open: 0.3,
        ..Mouth::default()
    };
    beast.add_head(Head {
        mouth: Some(mouth),
        ..Head::plain("face", "nose")
    });
    let body = beast.compile().unwrap();
    let pelt = Pelt::lay(&body, &[Hide::default()]).unwrap();
    let mut dressed = body.clone();
    dressed.set_hide(Some(&pelt));
    let tiles = dressed.hide().unwrap().tiles();
    assert!((200..5000).contains(&tiles.len()), "{}", tiles.len());
    let whole = body.without_openings();
    let far = tiles.iter().map(|tile| whole.bare_skin(tile.at).abs());
    let far = far.fold(0.0, f32::max);
    assert!(far < 0.01, "a piece hangs {far} from the skin");
}

#[test]
fn pieces_ride_up_on_what_is_sculpted_under_them() {
    let (armature, _) = beast();
    let body = armature.compile().unwrap();
    let pelt = Pelt::lay(&body, &[hide(0.02)]).unwrap();
    // A thick roll along the flank.
    let mut clay = Clay::new(body.clone());
    let mut stroke = Scar::sculpting(Brush::Inflate, 0.08, 1.0);
    let side = |z: f32| body.raycast(Vec3::new(1.0, 0.52, z), Vec3::NEG_X).unwrap();
    for i in 0..=12 {
        stroke.extend(clay.bind(side(0.1 + 0.02 * i as f32)));
    }
    clay.follow(&body, &[vec![stroke]]);
    let mut dressed = body.clone();
    dressed.set_clay(Some(Arc::new(clay)));
    let bare = dressed.clone();
    dressed.set_hide(Some(&pelt));
    let hit = |field: &Field| {
        field
            .raycast(Vec3::new(1.0, 0.52, 0.2), Vec3::NEG_X)
            .unwrap()
    };
    let raised = hit(&bare).x - side(0.2).x;
    assert!(raised > 0.012, "the roll is only {raised} high");
    let worn = dressed.hide().unwrap();
    let covered = (0..40).filter(|i| {
        let from = Vec3::new(1.0, 0.5 + 0.001 * *i as f32, 0.2);
        let at = bare.raycast(from, Vec3::NEG_X).unwrap();
        worn.at(at).cover > 0.5
    });
    let covered = covered.count();
    assert!(covered > 35, "only {covered} of 40 places wear anything");
}

#[test]
fn lids_wear_it_too() {
    let (mut armature, _) = beast();
    let bare = armature.compile().unwrap();
    let from = Vec3::new(1.0, 0.52, 0.2);
    let at = bare.raycast(from, Vec3::NEG_X).unwrap();
    let mut eye = Eye::on("eye", &bare, at, 0.05).unwrap();
    eye.open = 0.4;
    eye.sunk = 0.1;
    armature.add_eye(eye);
    let body = armature.compile().unwrap();
    let pelt = Pelt::lay(&body, &[hide(0.01)]).unwrap();
    let mut dressed = body.clone();
    dressed.set_hide(Some(&pelt));
    let tiles = dressed.hide().unwrap().tiles();
    // The ball stands out of the flank, and the lids go around it.
    let middle = body.eyes()[0].center;
    let on_lids = (0..400).filter_map(|i| {
        let [y, z] = [i / 20, i % 20].map(|k| (k as f32 - 9.5) * 0.004);
        let from = middle + Vec3::new(0.3, y, z);
        let p = body.raycast(from, Vec3::NEG_X)?;
        body.eye_at(p).is_none().then_some(p)
    });
    let on_lids: Vec<Vec3> = on_lids.collect();
    let bald = |p: &&Vec3| tiles.iter().all(|tile| tile.at.distance(**p) > 0.012);
    let bald = on_lids.iter().filter(bald).count();
    assert!(on_lids.len() > 100, "only {} hit a lid", on_lids.len());
    assert!(bald * 20 < on_lids.len(), "{bald} of {}", on_lids.len());
}

#[test]
fn skin_that_a_limb_hid_wears_it_once_the_limb_swings_away() {
    let mut armature = Armature::new("body.0", joint(0.0, 0.5, -0.4, 0.12));
    let end = joint(0.0, 0.5, 0.4, 0.12);
    armature.grow(Armature::ROOT, "body.1", end, Bone::default());
    let hip = joint(0.06, 0.48, 0.0, 0.07);
    let hip = armature.sprout(Armature::ROOT, None, "leg.0", hip);
    let knee = joint(0.2, 0.42, 0.24, 0.06);
    armature.grow(hip, "leg.1", knee, Bone::default());
    let rest = armature.compile().unwrap();
    let pelt = Pelt::lay(&rest, &[hide(0.02)]).unwrap();
    // From along the flank to straight out.
    let mut away = Pose::default();
    away.bend(hip, Quat::from_rotation_y(1.1));
    let bare = armature.compile_posed(&away).unwrap();
    let mut dressed = bare.clone();
    dressed.set_hide(Some(&pelt));
    let tiles = dressed.hide().unwrap().tiles();
    let sizes = tiles
        .iter()
        .map(|tile| 2.0 * tile.look.half[0].max(tile.look.half[1]));
    let largest = sizes.fold(0.0, f32::max);
    let bald = |p: &Vec3| tiles.iter().all(|tile| tile.at.distance(*p) > 0.02);
    let points = skin(&bare);
    let bald = points.iter().filter(|p| bald(p)).count();
    assert!(largest < 0.04, "a piece is {largest} long");
    assert!(bald * 25 < points.len(), "{bald} places are bald");
}

/// A mask of one dab on the flank at `z`, with a soft edge.
fn dab(name: &str, rest: &Field, z: f32) -> Mask {
    let at = |z: f32| {
        let from = Vec3::new(1.0, 0.52, z);
        rest.raycast(from, Vec3::NEG_X).unwrap()
    };
    let clay = Clay::new(rest.clone());
    let mut stroke = Scar::painting(name.into(), 0.12, 1.0);
    for i in 0..4 {
        stroke.extend(clay.bind(at(z + 0.002 * i as f32)));
    }
    let mut mask = Mask::new(name.into(), rest);
    mask.follow(rest, &[vec![stroke]]);
    mask
}

fn patch(name: &str, size: f32, color: Vec3) -> Hide {
    let mut patch = hide(size);
    patch.name = name.into();
    patch.mask = Some(name.into());
    patch.zones.iter_mut().for_each(|grain| grain.color = color);
    patch
}

#[test]
fn patches_lie_where_their_mask_is_painted_and_thin_out() {
    let (armature, _) = beast();
    let rest = armature.compile().unwrap();
    let masks = [dab("young", &rest, 0.2), dab("old", &rest, -0.25)];
    let hides = [patch("young", 0.008, Vec3::X), patch("old", 0.014, Vec3::Z)];
    let laid = |hides: &[Hide]| {
        let mut dressed = rest.clone();
        let pelt = Pelt::lay_on(&rest, hides, &masks);
        dressed.set_hide(pelt.as_ref());
        dressed
            .hide()
            .map_or(Vec::new(), |hide| hide.tiles().to_vec())
    };
    let tiles = laid(&hides);
    let paint = masks.each_ref().map(|mask| mask.on(&rest));
    let much = |tile: &Tile| paint.each_ref().map(|paint| paint.at(tile.at, None));
    let is_young = |tile: &&Tile| tile.look.color.x > tile.look.color.z;
    let young: Vec<Tile> = tiles.iter().filter(is_young).copied().collect();
    let old: Vec<Tile> = tiles
        .iter()
        .filter(|tile| !is_young(tile))
        .copied()
        .collect();
    assert!(
        young.len() > 40 && old.len() > 15,
        "{} {}",
        young.len(),
        old.len()
    );
    assert!(young.iter().all(|tile| much(tile)[0] > 0.02));
    assert!(old.iter().all(|tile| much(tile)[1] > 0.02));

    // Small and flat ones at the edge, and few of them.
    let mean = |from: f32, to: f32, what: fn(&Tile) -> f32| {
        let some = young
            .iter()
            .filter(|tile| (from..to).contains(&much(tile)[0]));
        let some: Vec<f32> = some.map(what).collect();
        some.iter().sum::<f32>() / some.len().max(1) as f32
    };
    let sizes = [(0.02, 0.4), (0.9, 1.1)].map(|(a, b)| mean(a, b, |tile| tile.look.half[0]));
    let highs = [(0.02, 0.4), (0.9, 1.1)].map(|(a, b)| mean(a, b, |tile| tile.look.high));
    assert!(sizes[0] > 0.0 && sizes[0] < 0.8 * sizes[1], "{sizes:?}");
    assert!(highs[0] < 0.7 * highs[1], "{highs:?}");

    // Without paint there is nothing, and with a base there is no bald skin around a patch.
    assert!(Pelt::lay_on(&rest, &hides, &[]).is_none_or(|pelt| pelt.count() == 0));
    let mut base = hide(0.02);
    base.zones
        .iter_mut()
        .for_each(|grain| grain.color = Vec3::Y);
    let all = laid(&[hides[0].clone(), base.clone()]);
    let bare = skin(&rest).into_iter().filter(|p| {
        let near = |tile: &Tile| tile.at.distance(*p) < 0.03;
        !all.iter().any(near)
    });
    assert_eq!(bare.count(), 0);
    let in_core = all.iter().filter(|tile| much(tile)[0] > 0.7);
    assert!(in_core.clone().count() > 20);
    assert!(
        in_core
            .clone()
            .all(|tile| tile.look.color.y < tile.look.color.x)
    );

    // Those that are missing stay so.
    let full = laid(&[base.clone()]).len() as f32;
    base.zones.iter_mut().for_each(|grain| grain.missing = 0.3);
    let left = laid(&[base]).len() as f32 / full;
    assert!((0.62..0.78).contains(&left), "{left} are left");
}
