//! Skin of a wing in an exported file, from spread to folded.

use std::collections::HashMap;

use flesh_kernel::{Armature, Bone, Joint, Move, Pose, Quat, Root, Stance, Vec3, Web};
use flesh_mesh::{Clip, Model};

/// An arm with two long fingers, skin between them and skin behind the arm.
fn wing() -> Armature {
    let joint = |x: f32, y: f32, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.4 * radius);
    let mut body = Armature::new("hip", joint(0.0, -0.8, 0.09));
    let chest = joint(0.0, 0.1, 0.11);
    let chest = body.grow(Armature::ROOT, "chest", chest, Bone::default());
    let shoulder = body.sprout(chest, None, "arm.0", joint(0.1, 0.0, 0.05));
    let elbow = joint(0.45, -0.15, 0.035);
    let elbow = body.grow(shoulder, "arm.1", elbow, Bone::default());
    let wrist = body.grow(elbow, "arm.2", joint(1.0, 0.2, 0.025), Bone::default());
    for (finger, turn) in [-10.0_f32, -65.0].into_iter().enumerate() {
        let (sin, cos) = turn.to_radians().sin_cos();
        let mut last = wrist;
        for i in 0..3 {
            let far = 0.02 + 0.5 * i as f32;
            let at = joint(1.0 + far * cos, 0.2 + far * sin, 0.013 - 0.002 * i as f32);
            let name = format!("finger{finger}.{i}");
            last = match i {
                0 => body.sprout(last, None, name, at),
                _ => body.grow(last, name, at, Bone::default()),
            };
        }
    }
    let on = |home: &str, along| Root::on(home, along);
    let fingers = [0, 1].map(|i| {
        vec![
            on(&format!("finger{i}.1"), 0.0),
            on(&format!("finger{i}.2"), 0.97),
        ]
    });
    let arm = [
        vec![on("arm.2", 1.0), on("arm.1", 0.0)],
        vec![on("finger1.2", 0.97), on("chest", 0.1)],
    ];
    for (name, sides) in [("tip", fingers), ("arm", arm)] {
        body.add_web(Web {
            name: name.into(),
            sides,
            thickness: 0.0025,
            hollow: 0.35,
            hangs: name == "arm",
        });
    }
    body
}

/// Where the skin of a model is at a frame of a clip, as a game would show it.
fn played(model: &Model, clip: &Clip, frame: usize, version: usize) -> Vec<Vec3> {
    let mut placed: Vec<(Quat, Vec3)> = Vec::new();
    for (i, joint) in model.joints.iter().enumerate() {
        let on = joint.parent.map(|parent| placed[parent]);
        let (on, from) = on.unwrap_or_default();
        let start = joint.parent.map(|parent| &model.joints[parent]);
        let (back, start) = start.map_or_else(Default::default, |parent| {
            (parent.turn.inverse(), parent.position)
        });
        let track = clip.tracks.iter().find(|track| track.joint == i);
        let turn = track.map_or(back * joint.turn, |track| track.turns[frame]);
        let place = track.and_then(|track| track.places.get(frame).copied());
        let place = place.unwrap_or(back * (joint.position - start));
        placed.push((on * turn, from + on * place));
    }
    let shape = &model.pieces[0].versions[version];
    let mut points = shape.mesh.points.clone();
    for (bend, strengths) in &clip.bends {
        for (i, by, _) in &model.bends[*bend].moves[version] {
            points[*i as usize] += *by * strengths[frame];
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
fn a_wing_folds_the_same_in_a_game() {
    let body = wing();
    let field = body.compile().unwrap();
    let mut model = Model::new("wing", &body, &field).unwrap();
    let names: Vec<_> = model.bends.iter().map(|bend| &*bend.name).collect();
    for name in ["tip_fold_edge", "arm_fold0_middle", "arm_fold1_edge"] {
        assert!(names.contains(&name), "{names:?}");
    }
    for shape in &model.pieces[0].versions {
        let mut sides = HashMap::new();
        for quad in &shape.mesh.quads {
            for k in 0..4 {
                *sides.entry((quad[k], quad[(k + 1) % 4])).or_insert(0) += 1;
            }
        }
        for ((a, b), count) in &sides {
            assert_eq!((*count, sides.get(&(*b, *a))), (1, Some(&1)), "a hole");
        }
    }

    let mut pose = Pose::default();
    let mut scene = Move::new("fold", 10, false);
    scene.set_key(0, Stance::of(&body, &pose));
    for (joint, turn) in [
        ("arm.0", -57.0_f32),
        ("arm.1", 110.0),
        ("finger0.0", -117.0),
        ("finger1.0", -69.0),
    ] {
        let turn = Quat::from_rotation_z(turn.to_radians());
        pose.bend(body.find(joint).unwrap(), turn);
    }
    scene.set_key(10, Stance::of(&body, &pose));
    model.add_moves(&body, None, &field, std::slice::from_ref(&scene), None);
    let clip = &model.clips[0];
    let shape = &model.pieces[0].versions[0];
    let bare = field.without_webs(|_| true);
    let is_skin = |p: &Vec3| bare.distance(*p).value > 0.01;
    let on_web: Vec<bool> = shape.mesh.points.iter().map(is_skin).collect();
    for frame in 0..=10 {
        let posed = scene.at(&body, None, frame as f32).unwrap();
        let posed = body.compile_posed(&posed).unwrap();
        let points = played(&model, clip, frame, 0);
        let points = points.iter().zip(&on_web).filter(|(_, is)| **is);
        // What lies in the closed fingers does not show.
        let away = points.map(|(p, _)| posed.distance(*p).value.max(0.0));
        let mut away: Vec<f32> = away.collect();
        away.sort_by(f32::total_cmp);
        let at = |part: f32| away[((away.len() - 1) as f32 * part) as usize];
        // The wing is 2.3 m long. Its pleats have a shape halfway out and one at the edge, and
        // are only about right in between.
        let far = [at(0.5), at(0.95), at(0.99), at(1.0)];
        assert!(
            far[0] < 0.002 && far[1] < 0.015 && far[2] < 0.025 && far[3] < 0.06,
            "{frame}: {far:?}"
        );
    }
}
