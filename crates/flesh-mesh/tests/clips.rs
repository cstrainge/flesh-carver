//! Moves of a creature as animation clips in an exported file.

use std::{io::Cursor, sync::Arc};

use flesh_kernel::{
    Armature, Bone, Expression, Eye, Floor, Head, HeadMap, Joint, Mouth, Move, Pose, Quat, Stance,
    Vec3,
};
use flesh_mesh::{Clip, Model, Surface, write_fbx, write_unreal_fbx};

/// The skin of the deer in `pieces`.
fn deer_map() -> Arc<HeadMap> {
    let file = include_str!("../../../pieces/deer.flesh");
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

/// Where the skin of a model is at a frame of a clip, as a game would show it.
fn played(model: &Model, clip: &Clip, frame: usize) -> Vec<Vec3> {
    let mut placed: Vec<(Quat, Vec3)> = Vec::new();
    for (i, joint) in model.joints.iter().enumerate() {
        let (on, from) = joint
            .parent
            .map_or_else(Default::default, |parent| placed[parent]);
        let (back, start) = joint.parent.map_or_else(Default::default, |parent| {
            let parent = &model.joints[parent];
            (parent.turn.inverse(), parent.position)
        });
        let track = clip.tracks.iter().find(|track| track.joint == i);
        let turn = track.map_or(back * joint.turn, |track| track.turns[frame]);
        let place = track.and_then(|track| track.places.get(frame).copied());
        let place = place.unwrap_or(back * (joint.position - start));
        placed.push((on * turn, from + on * place));
    }
    let shape = &model.pieces[0].versions[0];
    let mut points = shape.mesh.points.clone();
    let mut add = |moves: &flesh_mesh::Moves, share: f32| {
        for (i, by, _) in moves {
            points[*i as usize] += *by * share;
        }
    };
    for (bend, strengths) in &clip.bends {
        if let Some(moves) = model.bends[*bend].moves.first() {
            add(moves, strengths[frame]);
        }
    }
    for (face, strengths) in &clip.faces {
        let mut moves = model.faces[*face].moves.iter();
        if let Some((_, versions)) = moves.find(|(piece, _)| *piece == 0) {
            add(&versions[0], strengths[frame]);
        }
    }
    let points = points.iter().zip(&shape.weights);
    let points = points.map(|(p, weights)| {
        let moved = weights.iter().map(|(j, share)| {
            let (turn, place) = placed[*j];
            let joint = &model.joints[*j];
            (turn * (joint.turn.inverse() * (*p - joint.position)) + place) * *share
        });
        moved.sum::<Vec3>()
    });
    points.collect()
}

#[test]
fn it_looks_cocks_its_head_and_blinks_once_as_a_clip() {
    let joint = |y, z, radius| Joint::new(Vec3::new(0.0, y, z), radius, 0.03);
    let mut armature = Armature::new("chest", joint(0.0, 0.0, 0.07));
    let neck = joint(0.3, 0.1, 0.045);
    let neck = armature.grow(Armature::ROOT, "neck", neck, Bone::default());
    armature.grow(neck, "nose", joint(0.28, 0.35, 0.02), Bone::default());
    armature.add_head(Head {
        name: "head".into(),
        home: "nose".into(),
        map: deer_map(),
        overhang: Head::OVERHANG,
        up: Vec3::Y,
        softness: 0.12,
        mouth: Some(Mouth::default()),
    });
    let bald = armature.compile().unwrap();
    for (name, x) in [("eye_left", 1.0), ("eye_right", -1.0)] {
        let seat = Vec3::new(0.06 * x, 0.34, 0.2);
        armature.add_eye(Eye::on(name, &bald, seat, 0.012).unwrap());
    }
    armature.set_expression(Expression {
        name: "jawOpen".into(),
        openings: vec![("head".into(), 0.5)],
        ..Expression::default()
    });
    let field = armature.compile().unwrap();
    let mut model = Model::new("creature", &armature, &field).unwrap();

    let mut scene = Move::new("look", 40, false);
    let mut pose = Pose::default();
    let hold = |scene: &mut Move, frame, pose: &Pose| {
        scene.set_key(frame, Stance::of(&armature, pose));
    };
    hold(&mut scene, 0, &pose);
    pose.open("eye_left.look_front", Some(0.5));
    pose.bend(neck, Quat::from_rotation_z(0.5));
    pose.express("jawOpen", 0.6);
    hold(&mut scene, 20, &pose);
    scene.blink(&armature, None, 30);
    model.add_moves(&armature, None, &field, std::slice::from_ref(&scene), None);
    let [clip] = &model.clips[..] else {
        panic!("there is one move");
    };
    let moved = |name: &str| {
        let mut tracks = clip.tracks.iter();
        tracks.any(|track| model.joints[track.joint].name == name)
    };
    for name in [
        "neck",
        "eye_left",
        "eye_upper_lid_left",
        "eye_lower_lid_right",
    ] {
        assert!(moved(name), "{name} stays");
    }
    assert!(!moved("chest") && !moved("eye_right"));
    // The jaw is in the shape, and would open twice.
    assert!(!moved("head_jaw") && clip.faces.len() == 1);

    // Shut once, and only then.
    let upper = |joint: &str| {
        let mut tracks = clip.tracks.iter();
        let track = tracks.find(|track| model.joints[track.joint].name == joint);
        &track.unwrap().turns
    };
    let lid = upper("eye_upper_lid_left");
    let shut = (0..=40).filter(|i| lid[*i].angle_between(lid[0]) > 0.2);
    let shut: Vec<usize> = shut.collect();
    assert!(
        shut.contains(&30) && shut.iter().all(|i| (27..36).contains(i)),
        "{shut:?}"
    );

    for frame in [0, 10, 20, 30, 40] {
        let pose = scene.at(&armature, None, frame as f32).unwrap();
        let posed = armature.compile_posed(&pose).unwrap();
        let posed = Surface::skin(&posed);
        let skin = played(&model, clip, frame);
        // Around the bent neck, skin on bones never quite does what flesh does. What sits
        // on one bone does.
        let weights = &model.pieces[0].versions[0].weights;
        let spread = |firm: bool| {
            let is_firm = |weights: &[(usize, f32)]| weights.iter().any(|(_, w)| *w > 0.99);
            let points = skin.iter().zip(weights);
            let points = points.filter(|(_, weights)| !firm || is_firm(weights));
            let mut away: Vec<f32> = points.map(|(p, _)| posed.distance(*p).abs()).collect();
            away.sort_by(f32::total_cmp);
            [0.5, 0.9].map(|part| away[(away.len() as f32 * part) as usize])
        };
        let ([half, nearly], [firm, most]) = (spread(false), spread(true));
        println!("{frame}: {half} {nearly}, {firm} {most}");
        assert!(half < 0.002 && nearly < 0.01, "{frame}: {half} {nearly}");
        assert!(firm < 0.0005 && most < 0.005, "{frame}: {firm} {most}");
    }

    let mut file = Cursor::new(Vec::new());
    write_fbx(&model.joined(), None, &mut file).unwrap();

    // Unreal gets the same moves with one mesh, z up and the ground at 0.
    let one = model.for_unreal(Some(-0.1));
    assert!(one.pieces.len() == 1 && model.pieces.len() == 4);
    let sizes = |model: &Model| model.sizes();
    assert_eq!(sizes(&one), sizes(&model));
    for frame in [0, 20, 30] {
        let ours = played(&model, clip, frame);
        let theirs = played(&one, &one.clips[0], frame);
        for (a, b) in ours.iter().zip(theirs) {
            let a = Vec3::new(a.x, -a.z, a.y + 0.1);
            assert!(a.distance(b) < 1e-4, "{a} against {b} at {frame}");
        }
    }
    let mut file = Cursor::new(Vec::new());
    write_unreal_fbx(&one, Some("skins"), &mut file).unwrap();
    let file = file.into_inner();
    let has = |text: &str| file.windows(text.len()).any(|part| part == text.as_bytes());
    for name in [
        "root",
        "creature_look",
        "creature_flesh",
        "creature_skin_normal.png",
        "creature_eye_color.png",
        "creature_tooth_color.png",
    ] {
        assert!(has(name), "no {name}");
    }
    assert!(!has("Bend every joint"));
}

#[test]
fn a_foot_on_the_floor_stays_put_in_a_clip() {
    let joint = |x, y| Joint::new(Vec3::new(x, y, 0.0), 0.05, 0.01);
    let mut armature = Armature::new("pelvis", joint(0.0, 1.0));
    let hip = armature.grow(Armature::ROOT, "hip", joint(0.12, 0.95), Bone::default());
    let knee = armature.grow(hip, "knee", joint(0.12, 0.5), Bone::default());
    let foot = armature.grow(knee, "foot", joint(0.12, 0.05), Bone::default());
    let field = armature.compile().unwrap();
    let mut dip = Move::new("dip", 20, false);
    let mut pose = Pose::default();
    dip.set_key(0, Stance::of(&armature, &pose));
    pose.shift(Vec3::new(0.0, -0.3, 0.1));
    let pose = armature.plant(&pose, &[(foot, Vec3::new(0.12, 0.05, 0.0))], Vec3::Z);
    dip.set_key(20, Stance::of(&armature, &pose));
    let slips = |floor: Option<&Floor>| {
        let mut model = Model::new("creature", &armature, &field).unwrap();
        model.add_moves(&armature, None, &field, std::slice::from_ref(&dip), floor);
        // The middle of the skin right around the foot.
        let middle = |frame: usize| {
            let start = played(&model, &model.clips[0], 0);
            let skin = played(&model, &model.clips[0], frame);
            let of_foot = start.iter().zip(skin).filter(|(at, _)| at.y < 0.05);
            let of_foot: Vec<Vec3> = of_foot.map(|(_, now)| now).collect();
            of_foot.iter().sum::<Vec3>() / of_foot.len() as f32
        };
        let home = middle(0);
        let slips = (0..=20).map(|frame| middle(frame).distance(home));
        slips.fold(0.0, f32::max)
    };
    let [free, stands] = [slips(None), slips(Some(&Floor::level(0.0)))];
    assert!(stands < 0.5 * free, "{stands} against {free}");
}

#[test]
fn a_loose_tail_trails_behind_in_a_clip() {
    let joint = |x, y| Joint::new(Vec3::new(x, y, 0.0), 0.05, 0.01);
    let tail = |loose: f32| {
        let mut armature = Armature::new("body", joint(0.0, 0.0));
        let mut last = armature.grow(Armature::ROOT, "hip", joint(0.0, 0.4), Bone::default());
        for (i, name) in ["tail1", "tail2", "tail3"].into_iter().enumerate() {
            let at = Joint {
                loose,
                ..joint(0.3 * (i + 1) as f32, 0.4)
            };
            last = armature.grow(last, name, at, Bone::default());
        }
        armature
    };
    let clip = |loose: f32| {
        let armature = tail(loose);
        let field = armature.compile().unwrap();
        let mut wag = Move::new("wag", 24, true);
        for (frame, angle) in [(0, -0.6), (12, 0.6)] {
            let mut pose = Pose::default();
            let hip = armature.find("hip").unwrap();
            pose.bend(hip, Quat::from_rotation_z(angle));
            wag.set_key(frame, Stance::of(&armature, &pose));
        }
        let mut model = Model::new("rat", &armature, &field).unwrap();
        model.add_moves(&armature, None, &field, &[wag], None);
        let track = |name: &str| {
            let mut tracks = model.clips[0].tracks.iter();
            let track = tracks.find(|track| model.joints[track.joint].name == name);
            track.map(|track| track.turns.clone())
        };
        (track("hip"), track("tail1"))
    };
    let (stiff_hip, stiff) = clip(0.0);
    let (hip, loose) = clip(0.6);
    assert!(stiff.is_none(), "it goes with the hip");
    let loose = loose.expect("it swings");
    // What the artist posed stays, and the loop still closes.
    let same = stiff_hip.unwrap().into_iter().zip(hip.unwrap());
    assert!(same.into_iter().all(|(a, b)| a.angle_between(b) < 1e-3));
    assert!(loose[0].angle_between(loose[24]) < 1e-3);
    let far = loose.iter().map(|turn| turn.angle_between(loose[0]));
    assert!(far.fold(0.0, f32::max) > 0.05);
}
