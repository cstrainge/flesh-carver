use std::sync::Arc;

use flesh_kernel::{
    Armature, Bone, Brush, Clay, Eye, Field, Grain, Head, Hide, Joint, JointId, Mask, Mouth, Pelt,
    Pose, Quat, Scar, Vec2, Vec3,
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

#[test]
fn painted_pieces_thin_out_where_the_paint_ends() {
    let (armature, _) = beast();
    let rest = armature.compile().unwrap();
    let painted = Hide {
        painted: vec!["scales".into()],
        ..hide(0.015)
    };
    let pelt = Pelt::lay(&rest, std::slice::from_ref(&painted)).unwrap();
    let up = |x: f32, z: f32| {
        rest.raycast(Vec3::new(x, 2.0, z), Vec3::NEG_Y)
            .expect("the back is there")
    };
    let mut mask = Mask::new("scales".into(), &rest);
    assert_eq!(pelt.painted(&[mask.clone()]).count(), 0);

    let mut stroke = Scar::painting("scales".into(), 0.12, 1.0);
    for i in 0..=8 {
        stroke.extend(Clay::new(rest.clone()).bind(up(0.0, -0.04 + 0.01 * i as f32)));
    }
    mask.follow(&rest, &[vec![stroke]]);
    let patch = pelt.painted(&[mask.clone()]);
    assert!(patch.count() > 20, "{} pieces", patch.count());
    assert!(4 * patch.count() < pelt.count());
    let mut dressed = rest.clone();
    dressed.set_hide(Some(&patch));
    assert_eq!(dressed.worn(up(0.0, 0.0)).unwrap().cover, 1.0);
    assert_eq!(dressed.worn(up(0.0, 0.35)).unwrap().cover, 0.0);

    // Out where the paint ends they are smaller and flatter than in the middle.
    let on = mask.on(&rest);
    let average = |low: f32, high: f32| {
        let tiles = dressed.hide().unwrap().tiles().iter();
        let tiles = tiles.filter(|tile| (low..=high).contains(&on.at(tile.at, None)));
        let sizes: Vec<_> = tiles
            .map(|tile| Vec2::new(tile.look.high, tile.look.half[0]))
            .collect();
        assert!(sizes.len() > 3, "{} from {low} to {high}", sizes.len());
        sizes.iter().sum::<Vec2>() / sizes.len() as f32
    };
    let [middle, edge] = [average(0.95, 1.0), average(0.1, 0.6)];
    assert!(edge.x < 0.8 * middle.x, "{edge} and {middle}");
    assert!(edge.y < 0.95 * middle.y, "{edge} and {middle}");
    // And the bare skin shows through them, so that the last ones don't lie there like coins.
    let solid = |low: f32, high: f32| {
        let tiles = dressed.hide().unwrap().tiles().iter();
        let tiles = tiles.filter(|tile| (low..=high).contains(&on.at(tile.at, None)));
        tiles.map(|tile| tile.look.solid).fold(1.0, f32::min)
    };
    assert!(solid(0.99, 1.0) > 0.99);
    assert!(solid(0.1, 0.6) < 0.3);

    // On top of another hide they take its place and leave the rest of it alone.
    let mut below = hide(0.03);
    below
        .zones
        .iter_mut()
        .for_each(|grain| grain.color = Vec3::X);
    let both = Pelt::lay(&rest, &[below, painted]).unwrap();
    dressed.set_hide(Some(&both.painted(&[mask])));
    let tiles = dressed.hide().unwrap().tiles().iter();
    assert!(tiles.clone().all(|tile| tile.look.solid == 1.0));
    let red = |p: Vec3| dressed.worn(p).unwrap().color.x;
    assert!(red(up(0.0, 0.0)) < 0.3);
    assert!(red(up(0.0, 0.35)) > 0.3);
}

#[test]
fn missing_pieces_leave_bare_skin() {
    let (armature, _) = beast();
    let rest = armature.compile().unwrap();
    let mut gappy = hide(0.015);
    let whole = Pelt::lay(&rest, &[gappy.clone()]).unwrap();
    gappy.zones.iter_mut().for_each(|grain| grain.missing = 0.3);
    let gappy = Pelt::lay(&rest, &[gappy]).unwrap();
    let left = gappy.count() as f32 / whole.count() as f32;
    assert!((0.6..0.8).contains(&left), "{left} are left");
    let mut dressed = rest.clone();
    let bare = |body: &Field| {
        let places = (0..400).map(|i| {
            let (x, z) = (
                (i % 10) as f32 * 0.004 - 0.018,
                (i / 10) as f32 * 0.005 - 0.1,
            );
            rest.raycast(Vec3::new(x, 2.0, z), Vec3::NEG_Y).unwrap()
        });
        places
            .filter(|p| body.worn(*p).unwrap().height < 1e-5)
            .count()
    };
    dressed.set_hide(Some(&whole));
    let grooves = bare(&dressed);
    dressed.set_hide(Some(&gappy));
    let gaps = bare(&dressed);
    assert!(
        gaps > 2 * grooves && gaps < 300,
        "{gaps} of 400 places are bare, and {grooves} with all pieces"
    );
}

#[test]
fn where_patches_meet_the_one_with_more_paint_gets_the_place() {
    let (armature, _) = beast();
    let rest = armature.compile().unwrap();
    let names = ["faint", "strong"];
    let hides = names.map(|name| Hide {
        painted: vec![name.into()],
        ..hide(0.015)
    });
    // The second one covers the end of the first.
    let masks = [(names[0], -0.05, 0.6), (names[1], 0.03, 1.0)].map(|(name, from, strength)| {
        let mut stroke = Scar::painting(name.into(), 0.12, strength);
        for i in 0..=8 {
            let above = Vec3::new(0.0, 2.0, from + 0.01 * i as f32);
            let p = rest.raycast(above, Vec3::NEG_Y).unwrap();
            stroke.extend(Clay::new(rest.clone()).bind(p));
        }
        let mut mask = Mask::new(name.into(), &rest);
        mask.follow(&rest, &[vec![stroke]]);
        mask
    });
    let count = |hides: &[Hide]| {
        let pelt = Pelt::lay(&rest, hides).unwrap().painted(&masks);
        let mut dressed = rest.clone();
        dressed.set_hide(Some(&pelt));
        let [faint, strong] = [0, 1].map(|i| masks[i].on(&rest));
        let tiles = dressed.hide().unwrap().tiles().to_vec();
        let clearly = |tile: &&flesh_kernel::Tile| {
            strong.at(tile.at, None) > faint.at(tile.at, None) + 0.1
                && faint.at(tile.at, None) > 0.3
        };
        tiles.iter().filter(clearly).count()
    };
    // By itself the faint one is there as well.
    assert!(count(&hides[..1]) > 5);
    let mut bare = hides.clone();
    bare[1].zones.iter_mut().for_each(|grain| grain.size = 0.0);
    assert_eq!(count(&bare), 0, "it is still there");
    assert!(count(&hides) > 5);
}

#[test]
fn pieces_look_like_the_side_that_they_face() {
    // A leg along the flank, with folds where they meet.
    let mut armature = Armature::new("body.0", joint(0.0, 0.5, -0.4, 0.12));
    let end = joint(0.0, 0.5, 0.4, 0.06);
    armature.grow(Armature::ROOT, "body.1", end, Bone::default());
    let hip = joint(0.06, 0.45, 0.0, 0.08);
    let hip = armature.sprout(Armature::ROOT, None, "leg.0", hip);
    let knee = joint(0.2, 0.42, 0.24, 0.03);
    armature.grow(hip, "leg.1", knee, Bone::default());
    let mut rest = armature.compile().unwrap();
    let mut hide = hide(0.02);
    let colors = [Vec3::X, Vec3::Y, Vec3::Z];
    for (grain, color) in hide.zones.iter_mut().zip(colors) {
        (grain.color, grain.marks) = (color, 0.0);
    }
    let edges = hide.edges;
    let pelt = Pelt::lay(&rest, &[hide]).unwrap();
    rest.set_hide(Some(&pelt));
    let (mut seen, mut mixed) = ([0; 3], 0);
    for tile in rest.hide().unwrap().tiles() {
        // Close to where one side goes over into the next, it can be either.
        if edges.iter().any(|edge| (tile.out.y - edge).abs() < 0.36) {
            continue;
        }
        let zone = edges.iter().filter(|edge| tile.out.y < **edge).count();
        let of = colors.map(|color| color.dot(tile.look.color));
        // What comes out of a fold takes on some of the colors around it.
        let part = of[zone] / of.iter().sum::<f32>();
        assert!(part > 0.5, "{zone}: {tile:?}");
        mixed += usize::from(part < 0.9);
        seen[zone] += 1;
    }
    assert!(seen[0] > 5 && seen[1] > 20 && seen[2] > 5, "{seen:?}");
    assert!(
        20 * mixed < seen.iter().sum::<usize>(),
        "{mixed} mixed ones"
    );
}

/// A straight limb in this hide, and places on its side, all of them `step` from the next.
fn dressed_limb(hide: Hide, step: f32) -> (Field, Vec<Vec3>) {
    let mut armature = Armature::new("body.0", joint(0.0, 0.5, -0.4, 0.15));
    let end = joint(0.0, 0.5, 0.4, 0.15);
    armature.grow(Armature::ROOT, "body.1", end, Bone::default());
    let mut rest = armature.compile().unwrap();
    let pelt = Pelt::lay(&rest, &[hide]).unwrap();
    rest.set_hide(Some(&pelt));
    let places = (0..(0.5 / step) as usize).map(|i| {
        let from = Vec3::new(1.0, 0.52, -0.25 + step * i as f32);
        rest.raycast(from, Vec3::NEG_X).unwrap()
    });
    let places = places.collect();
    (rest, places)
}

#[test]
fn spots_run_on_from_one_piece_to_the_next() {
    let mut spotted = hide(0.04);
    for grain in &mut spotted.zones {
        (grain.color, grain.mark) = (Vec3::ONE, Vec3::ZERO);
        (grain.marks, grain.speckle) = (0.5, 0.0);
        (grain.uneven, grain.dirt, grain.rough) = (0.0, 0.0, 0.0);
    }
    spotted.mark_size = 0.2;
    let (body, places) = dressed_limb(spotted, 0.001);
    let shades: Vec<f32> = places
        .iter()
        .map(|p| body.worn(*p).unwrap().color.x)
        .collect();
    let [low, high] = [
        shades.iter().copied().fold(1.0, f32::min),
        shades.iter().copied().fold(0.0, f32::max),
    ];
    assert!(high - low > 0.6, "there are no spots: {low} to {high}");
    let jumps = shades.windows(2).map(|pair| (pair[0] - pair[1]).abs());
    let jump = jumps.fold(0.0, f32::max);
    assert!(
        jump < 0.2,
        "a spot stops at a border, with a step of {jump}"
    );
}

#[test]
fn ridges_are_sharp_and_no_steeper_than_rays_can_take() {
    let mut keeled = hide(0.05);
    for grain in &mut keeled.zones {
        (grain.relief, grain.ridge, grain.dome) = (0.1, 3.0, 0.3);
        (grain.uneven, grain.lean, grain.rough) = (0.0, 0.0, 0.0);
    }
    let (body, places) = dressed_limb(keeled, 0.0005);
    let tiles = body.hide().unwrap().tiles();
    let look = tiles[0].look;
    let [side, top] = [[0.5, -0.4], [0.0, -0.4]].map(|at| look.height(at, 1.0));
    assert!(top > 1.8 * side, "{top} on the ridge and {side} beside it");
    assert!(top > 0.1 * 0.05, "the ridge is only {top} high");
    let heights = places.iter().map(|p| body.worn(*p).unwrap().height);
    let heights: Vec<f32> = heights.collect();
    let slopes = heights
        .windows(2)
        .map(|pair| (pair[0] - pair[1]).abs() / 0.0005);
    let steep = slopes.fold(0.0, f32::max);
    let most = body.hide().unwrap().slope();
    assert!(steep < most + 0.1, "{steep} is steeper than {most}");
}

#[test]
fn small_pieces_grow_where_a_pose_opens_the_skin() {
    let (armature, knee) = beast();
    let rest = armature.compile().unwrap();
    let pelt = Pelt::lay(&rest, &[hide(0.02)]).unwrap();
    let uncovered = |pose: &Pose| {
        let bare = armature.compile_posed(pose).unwrap();
        let mut dressed = bare.clone();
        dressed.set_hide(Some(&pelt));
        let tiles = dressed.hide().unwrap().tiles().to_vec();
        let points = skin(&bare);
        let is_bald = |p: &&Vec3| tiles.iter().all(|tile| tile.reaches(**p) > 1.6);
        (
            points.iter().filter(is_bald).count() as f32 / points.len() as f32,
            tiles.len(),
        )
    };
    let (_, still) = uncovered(&Pose::default());
    assert!(still <= pelt.count(), "{still} pieces on a body that rests");
    let mut wide = Pose::default();
    wide.bend(knee, Quat::from_rotation_z(1.2));
    let (bald, _) = uncovered(&wide);
    assert!(bald < 0.02, "{bald} of the skin is bald");
}

#[test]
fn lined_up_rows_have_the_same_number_of_pieces() {
    let mut armature = Armature::new("body.0", joint(0.0, 0.5, -0.4, 0.1));
    let end = joint(0.0, 0.5, 0.4, 0.16);
    armature.grow(Armature::ROOT, "body.1", end, Bone::default());
    let rest = armature.compile().unwrap();
    // How far the middles on top are from the straight lines that run along it.
    let spread = |rails: f32| {
        let mut lined = hide(0.05);
        for grain in &mut lined.zones {
            (grain.rails, grain.uneven, grain.stagger) = (rails, 0.0, 0.0);
        }
        let mut body = rest.clone();
        body.set_hide(Some(&Pelt::lay(&rest, &[lined]).unwrap()));
        let tiles = body.hide().unwrap().tiles();
        let turn = |at: Vec3| at.x.atan2(at.y - 0.5);
        let middle = tiles
            .iter()
            .filter(|tile| turn(tile.at).abs() < 0.6 && tile.at.z.abs() < 0.3);
        let turns: Vec<f32> = middle.map(|tile| turn(tile.at)).collect();
        assert!(turns.len() > 10, "{} pieces", turns.len());
        let away = turns.iter().map(|a| {
            let near = turns.iter().filter(|b| (*a - **b).abs() < 0.05).count();
            1.0 / near as f32
        });
        away.sum::<f32>()
    };
    let [free, lined] = [0.0, 1.0].map(spread);
    assert!(lined < free, "{lined} lines instead of {free}");
}

#[test]
fn a_thin_ridge_leaves_the_sides_of_a_piece_flat() {
    let height = |keel: f32, x: f32| {
        let mut keeled = hide(0.05);
        for grain in &mut keeled.zones {
            (grain.relief, grain.ridge, grain.keel, grain.dome) = (0.05, 4.0, keel, 0.0);
            (grain.uneven, grain.lean, grain.rough) = (0.0, 0.0, 0.0);
        }
        let (body, _) = dressed_limb(keeled, 0.1);
        body.hide().unwrap().tiles()[0].look.height([x, -0.4], 1.0)
    };
    assert!(height(0.8, 0.0) > 1.5 * height(0.8, 0.5));
    assert!(height(0.8, 0.5) / height(0.8, 0.0) < height(0.0, 0.5) / height(0.0, 0.0));
}

#[test]
fn a_mouth_that_is_opened_for_an_export_wears_as_much_as_in_a_pose() {
    let joint = |z: f32, radius| Joint::new(Vec3::new(0.0, 0.0, z), radius, 0.02);
    let mut armature = Armature::new("neck", joint(0.0, 0.05));
    armature.grow(Armature::ROOT, "nose", joint(0.4, 0.004), Bone::default());
    armature.add_head(Head {
        mouth: Some(Mouth::default()),
        ..Head::plain("face", "nose")
    });
    let rest = armature.compile().unwrap();
    let pelt = Pelt::lay(&rest, &[hide(0.012)]).unwrap();
    let mut shut = rest.clone();
    shut.set_hide(Some(&pelt));
    let open = shut.with_mouths_open(0.8);
    let mut bare = open.clone();
    bare.wear(None);
    let points = skin(&bare);
    let bald = |body: &Field| {
        let tiles = body.hide().unwrap().tiles();
        let is_bald = |p: &&Vec3| tiles.iter().all(|tile| tile.reaches(**p) > 1.6);
        points.iter().filter(is_bald).count()
    };
    let mut posed = bare.clone();
    posed.set_hide(Some(&pelt));
    let [moved, posed] = [&open, &posed].map(bald);
    assert!(
        moved <= posed + points.len() / 100,
        "{moved} instead of {posed}"
    );
}

#[test]
fn only_ridges_make_a_hide_steeper_for_rays() {
    let slope = |ridge: f32| {
        let mut bumpy = hide(0.05);
        for grain in &mut bumpy.zones {
            (grain.relief, grain.ridge) = (0.4, ridge);
        }
        dressed_limb(bumpy, 0.1).0.hide().unwrap().slope()
    };
    let [flat, ridged] = [0.0, 3.0].map(slope);
    assert!(
        flat < 1.11 && ridged > 1.4,
        "{flat} without and {ridged} with"
    );
}

/// A scrap of a zone beside a wide one must not be filled with as many pieces as fit around the
/// whole limb.
#[test]
fn no_piece_is_a_sliver() {
    let (armature, _) = beast();
    let body = armature.compile().unwrap();
    let grain = Grain {
        size: 0.03,
        rails: 1.0,
        ..Grain::default()
    };
    let hide = Hide {
        zones: [grain; 3],
        ..Hide::default()
    };
    let mut worn = body.clone();
    worn.set_hide(Pelt::lay(&body, &[hide]).as_ref());
    let tiles = worn.hide().unwrap().tiles();
    assert!(tiles.len() > 100, "{}", tiles.len());
    for tile in tiles {
        let [wide, long] = tile.look.half;
        assert!(wide > 0.1 * long, "{:?} at {}", tile.look.half, tile.at);
    }
}
