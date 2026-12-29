//! Moves of a creature as animation clips in an exported file.

use std::{io::Cursor, sync::Arc};

use flesh_kernel::{
    Armature, Bone, Expression, Eye, Floor, Head, HeadMap, Joint, Mouth, Move, Pose, Quat, Stance,
    Take, Vec3,
};
use flesh_mesh::{Clip, JIGGLE, Model, Surface, write_fbx, write_glb, write_unreal_fbx};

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
        "_look",
        "creature_flesh",
        "creature_skin_normal.png",
        "creature_eye_color.png",
        "creature_tooth_color.png",
    ] {
        assert!(has(name), "no {name}");
    }
    assert!(!has("Bend every joint"));

    // Godot gets it with y up, and all that it shows is worked out from the file alone.
    let one = model.for_engine(Some(-0.1));
    let mut file = Vec::new();
    write_glb(&one, 0, Some("my skins"), &mut file).unwrap();
    let file = Glb::read(&file);
    assert_eq!(file.told["nodes"][0]["name"], "root");
    assert_eq!(file.told["images"][1]["uri"], "my%20skins/skin_color.png");
    assert_eq!(file.told["animations"][0]["name"], "look");
    let quads = one.pieces[0].versions[0].mesh.quads.len();
    let parts = file.told["meshes"][0]["primitives"].as_array().unwrap();
    let corners = parts.iter().map(|part| file.list(&part["indices"]).len());
    assert_eq!(corners.sum::<usize>(), 6 * quads);
    for frame in [0, 20, 30] {
        let mut theirs = file.played(frame);
        let points = played(&one, &one.clips[0], frame);
        let quads = one.pieces[0].versions[0].mesh.quads.iter();
        let mut ours: Vec<Vec3> = quads.flatten().map(|i| points[*i as usize]).collect();
        // The order is another, and seams have some points twice.
        for points in [&mut ours, &mut theirs] {
            let key = |p: &Vec3| (*p * 1e4).round().as_ivec3().to_array();
            points.sort_by_key(key);
            points.dedup_by_key(|p| key(p));
        }
        let near = |p: &Vec3, all: &[Vec3]| {
            let from = all.partition_point(|q| q.x < p.x - 3e-4);
            let all = all[from..].iter().take_while(|q| q.x < p.x + 3e-4);
            all.clone().any(|q| q.distance(*p) < 3e-4)
        };
        assert!(ours.iter().all(|p| near(p, &theirs)), "at {frame}");
        assert!(theirs.iter().all(|p| near(p, &ours)), "at {frame}");
    }
}

/// A `.glb`, read as an engine would.
struct Glb {
    told: serde_json::Value,
    bytes: Vec<u8>,
}

impl Glb {
    fn read(file: &[u8]) -> Self {
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(&file[..4], b"glTF");
        assert_eq!([number(4), number(8)], [2, file.len()]);
        let end = 20 + number(12);
        assert_eq!(
            (&file[16..20], &file[end + 4..end + 8]),
            (&b"JSON"[..], &b"BIN\0"[..])
        );
        assert_eq!(end + 8 + number(end), file.len());
        Self {
            told: serde_json::from_slice(&file[20..end]).unwrap(),
            bytes: file[end + 8..].to_vec(),
        }
    }

    /// All numbers of a list, one after the other.
    fn list(&self, which: &serde_json::Value) -> Vec<f32> {
        let list = &self.told["accessors"][which.as_u64().unwrap() as usize];
        let parts = match list["type"].as_str().unwrap() {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => 16,
        };
        let count = list["count"].as_u64().unwrap() as usize * parts;
        let bytes = |of: &serde_json::Value| {
            let view = &self.told["bufferViews"][of["bufferView"].as_u64().unwrap() as usize];
            let at = |name: &str| view[name].as_u64().unwrap() as usize;
            let bytes = &self.bytes[at("byteOffset")..][..at("byteLength")];
            let whole = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap()) as f32;
            match of["componentType"].as_u64().unwrap() {
                5123 => {
                    let pairs = bytes.chunks_exact(2);
                    pairs
                        .map(|b| u16::from_le_bytes([b[0], b[1]]).into())
                        .collect()
                }
                5125 => bytes.chunks_exact(4).map(whole).collect(),
                _ => {
                    let all = bytes.chunks_exact(4);
                    all.map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                        .collect::<Vec<f32>>()
                }
            }
        };
        let Some(sparse) = list.get("sparse") else {
            let all = bytes(list);
            assert_eq!(all.len(), count);
            return all;
        };
        let mut all = vec![0.0; count];
        let mut values = sparse["values"].clone();
        values["componentType"] = list["componentType"].clone();
        let values = bytes(&values);
        for (i, value) in bytes(&sparse["indices"]).iter().zip(values.chunks(parts)) {
            all[*i as usize * parts..][..parts].copy_from_slice(value);
        }
        all
    }

    /// Where the points of the mesh are at a frame of the first move.
    fn played(&self, frame: usize) -> Vec<Vec3> {
        let nodes = self.told["nodes"].as_array().unwrap();
        let clip = &self.told["animations"][0];
        let moved = |node: usize, path: &str| {
            let mut channels = clip["channels"].as_array().unwrap().iter();
            let channel = channels.find(|channel| {
                let target = &channel["target"];
                target["node"] == node && target["path"] == path
            })?;
            let sampler = &clip["samplers"][channel["sampler"].as_u64().unwrap() as usize];
            let all = self.list(&sampler["output"]);
            let parts = all.len() / self.list(&sampler["input"]).len();
            Some(all[frame * parts..][..parts].to_vec())
        };
        let skin = &self.told["skins"][0];
        let mut own = vec![glam::Mat4::IDENTITY; nodes.len()];
        for (i, node) in nodes.iter().enumerate() {
            let own_value = |path: &str| {
                let still = || serde_json::from_value(node.get(path)?.clone()).ok();
                moved(i, path).or_else(still)
            };
            let turn = own_value("rotation").map_or(Quat::IDENTITY, |v| Quat::from_slice(&v));
            let at = own_value("translation").map_or(Vec3::ZERO, |v| Vec3::from_slice(&v));
            own[i] *= glam::Mat4::from_rotation_translation(turn, at);
            // Children come after their parents.
            for child in node["children"].as_array().into_iter().flatten() {
                own[child.as_u64().unwrap() as usize] = own[i];
            }
        }
        let binds = self.list(&skin["inverseBindMatrices"]);
        let binds = binds.chunks(16).map(glam::Mat4::from_cols_slice);
        let bones: Vec<_> = own
            .iter()
            .zip(binds)
            .map(|(own, bind)| *own * bind)
            .collect();
        let mesh = nodes
            .iter()
            .position(|node| node.get("mesh").is_some())
            .unwrap();
        let strengths = moved(mesh, "weights").unwrap_or_default();
        let mut all = Vec::new();
        for part in self.told["meshes"][0]["primitives"].as_array().unwrap() {
            let has = &part["attributes"];
            let mut points = self.list(&has["POSITION"]);
            let targets = part["targets"].as_array().unwrap();
            assert_eq!(targets.len(), strengths.len());
            for (target, strength) in targets.iter().zip(&strengths) {
                let by = self.list(&target["POSITION"]);
                points
                    .iter_mut()
                    .zip(by)
                    .for_each(|(p, by)| *p += by * strength);
            }
            let (on, by) = (self.list(&has["JOINTS_0"]), self.list(&has["WEIGHTS_0"]));
            let shares = on.chunks(4).zip(by.chunks(4));
            all.extend(points.chunks(3).zip(shares).map(|(p, (on, by))| -> Vec3 {
                let p = Vec3::from_slice(p);
                let shares = on.iter().zip(by);
                shares
                    .map(|(bone, by)| bones[*bone as usize].transform_point3(p) * *by)
                    .sum()
            }));
        }
        all
    }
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

#[test]
fn soft_flesh_jiggles_in_a_clip_as_on_the_timeline() {
    let joint = |x, radius| Joint::new(Vec3::new(x, 0.0, 0.0), radius, 0.03);
    let body = |jiggle: f32, long: f32| {
        let mut body = Armature::new("hip", joint(-0.3 * long, 0.12));
        let chest = body.grow(Armature::ROOT, "chest", joint(0.1, 0.13), Bone::default());
        body.grow(chest, "neck", joint(0.1 + 0.3 * long, 0.1), Bone::default());
        body.set_jiggle(jiggle);
        body
    };
    let mut shake = Move::new("shake", 30, true);
    for (frame, angle) in [(0, 0.0), (8, 0.7), (16, -0.7), (24, 0.0)] {
        let mut pose = Pose::default();
        pose.bend(Armature::ROOT, Quat::from_rotation_z(angle));
        shake.set_key(frame, Stance::of(&body(0.0, 1.0), &pose));
    }
    let shake = &shake;
    let model = |own: &Armature, original: Option<&Armature>| {
        let field = own.compile().unwrap();
        let mut model = Model::variant("slug", own, original, &field).unwrap();
        let moves = std::slice::from_ref(shake);
        model.add_moves(own, original, &field, moves, None);
        model
    };
    let soft = body(0.8, 1.0);
    let [firm, soft_model] = [&body(0.0, 1.0), &soft].map(|own| model(own, None));
    let names = |model: &Model| -> Vec<String> {
        model
            .joints
            .iter()
            .map(|joint| joint.name.clone())
            .collect()
    };
    assert!(names(&firm).iter().all(|name| !name.ends_with(JIGGLE)));
    let bones = names(&soft_model);
    assert_eq!(
        bones.iter().filter(|name| name.ends_with(JIGGLE)).count(),
        2
    );

    // It is much closer to the skin on the timeline than if it only followed the bones.
    let take = Take::work_out(&soft, shake, None, None, |_| true).unwrap();
    let mut off = [0.0f32; 2];
    for frame in 0..=shake.frames {
        let pose = shake.at(&soft, None, frame as f32).unwrap();
        let there = soft.compile_posed(&pose).unwrap();
        let Some(drift) = take.drift(&there, frame as f32) else {
            continue;
        };
        let stiff = played(&firm, &firm.clips[0], frame as usize);
        let loose = played(&soft_model, &soft_model.clips[0], frame as usize);
        for (stiff, loose) in stiff.iter().zip(&loose) {
            let wanted = drift.carried(*stiff);
            off[0] += stiff.distance_squared(wanted);
            off[1] += loose.distance_squared(wanted);
        }
    }
    assert!(off[1] < 0.4 * off[0], "{off:?}");

    // A variant has the same bones, whatever its own flesh is like.
    let other = model(&body(0.0, 1.4), Some(&soft));
    assert_eq!(names(&other), bones);
}

#[test]
fn skin_bends_the_same_with_bones_for_soft_flesh() {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.03);
    let model = |jiggle: f32| {
        // Many limbs meet at the chest, more than a point has room for.
        let mut body = Armature::new("hip", joint(0.0, 0.5, -0.35, 0.11));
        let bone = Bone::default;
        let chest = joint(0.0, 0.5, 0.0, 0.13);
        let chest = body.grow(Armature::ROOT, "chest", chest, bone());
        let neck = body.grow(chest, "neck", joint(0.0, 0.62, 0.2, 0.09), bone());
        body.grow(neck, "head", joint(0.0, 0.75, 0.3, 0.08), bone());
        for (side, x) in [("left", 1.0), ("right", -1.0)] {
            let shoulder = joint(0.09 * x, 0.45, 0.02, 0.08);
            let shoulder = body.grow(chest, format!("shoulder_{side}"), shoulder, bone());
            let foot = joint(0.09 * x, 0.1, 0.02, 0.05);
            body.grow(shoulder, format!("foot_{side}"), foot, bone());
        }
        body.set_jiggle(jiggle);
        Model::new("dog", &body, &body.compile().unwrap()).unwrap()
    };
    let [firm, soft] = [0.0, 0.6].map(model);
    assert!(soft.joints.len() > firm.joints.len() + 3);
    let [ours, theirs] = [&soft, &firm].map(|model| &model.pieces[0].versions[0].weights);
    for (ours, theirs) in ours.iter().zip(theirs) {
        assert!(ours.len() <= 4);
        for (i, joint) in firm.joints.iter().enumerate() {
            let follows = |own: usize| {
                let own = &soft.joints[own];
                let is_soft = own.name.ends_with(JIGGLE);
                let own = own
                    .parent
                    .filter(|_| is_soft)
                    .map_or(own, |on| &soft.joints[on]);
                own.name == joint.name
            };
            let ours = ours.iter().filter(|(own, _)| follows(*own));
            let ours: f32 = ours.map(|(_, share)| share).sum();
            let theirs = theirs.iter().filter(|(own, _)| *own == i);
            let theirs: f32 = theirs.map(|(_, share)| share).sum();
            assert!(
                (ours - theirs).abs() < 0.2,
                "{}: {ours} {theirs}",
                joint.name
            );
        }
    }
}

/// The nodes right inside a stretch of a file: their names, where their values start, and
/// where they end.
fn nodes(file: &[u8], mut at: usize, end: usize) -> Vec<(String, usize, usize, usize)> {
    let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    let mut found = Vec::new();
    while at < end && number(at) > 0 {
        let name = at + 13..at + 13 + usize::from(file[at + 12]);
        let values = name.end;
        let name = String::from_utf8_lossy(&file[name]).into_owned();
        found.push((name, values, values + number(at + 8), number(at)));
        at = number(at);
    }
    found
}

#[test]
fn unreal_can_read_the_file() {
    let joint = |y| Joint::new(Vec3::Y * y, 0.05, 0.01);
    let mut armature = Armature::new("root", joint(0.0));
    let tip = armature.grow(Armature::ROOT, "arm.1", joint(0.4), Bone::default());
    armature.grow(tip, "arm.2", joint(0.8), Bone::default());
    let field = armature.compile().unwrap();
    let mut wave = Move::new("wave", 10, false);
    let mut pose = Pose::default();
    wave.set_key(0, Stance::of(&armature, &pose));
    pose.shift(Vec3::Z * 0.1);
    wave.set_key(10, Stance::of(&armature, &pose));
    let mut model = Model::new("imp", &armature, &field).unwrap();
    model.add_moves(&armature, None, &field, &[wave], None);
    let model = model.for_unreal(None);
    let mut file = Cursor::new(Vec::new());
    write_unreal_fbx(&model, Some("skins"), &mut file).unwrap();
    let file = file.into_inner();
    let top = nodes(&file, 27, file.len());
    // Only these bytes go together. Unreal refuses the file with any others.
    let names: Vec<&str> = top.iter().map(|node| &*node.0).collect();
    assert_eq!(names[..3], ["FBXHeaderExtension", "FileId", "CreationTime"]);
    let id = b"R\x10\0\0\0\x28\xb3\x2a\xeb\xb6\x24\xcc\xc2\xbf\xc8\xb0\x2a\xa9\x2b\xfc\xf1";
    assert_eq!(&file[top[1].1..top[1].3], id);
    assert_eq!(
        &file[top[2].1..top[2].3],
        b"S\x17\0\0\x001970-01-01 10:00:00:000"
    );
    // The nodes end with an empty one, and the footer comes right after.
    let footer = top.last().unwrap().3 + 13;
    let seal = b"\xfa\xbc\xab\x09\xd0\xc8\xd4\x66\xb1\x76\xfb\x83\x1c\xf7\x26\x7e";
    assert_eq!(&file[footer..footer + 16], seal);
    // Unreal renames shapes with dots in their names, and warns about each.
    let bends: Vec<&str> = model.bends.iter().map(|bend| &*bend.name).collect();
    assert!(
        !bends.is_empty() && bends.iter().all(|name| !name.contains('.')),
        "{bends:?}"
    );
    assert!(file.windows(8).any(|part| part == b"LOD2_imp"));
    // Everything needs its end mark, or Unreal leaves it out and says nothing.
    let objects = top.iter().find(|node| node.0 == "Objects").unwrap();
    let objects = nodes(&file, objects.2, objects.3);
    assert!(objects.iter().any(|node| node.0 == "AnimationLayer"));
    for (name, _, inside, end) in objects {
        assert!(end >= inside + 13, "{name} has no end mark");
        assert_eq!(file[end - 13..end], [0; 13], "{name} has no end mark");
    }
}
