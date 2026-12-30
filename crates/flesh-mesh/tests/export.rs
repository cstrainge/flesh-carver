use std::{collections::HashMap, io::Cursor, sync::Arc};

use glam::Quat;

use flesh_kernel::{
    Armature, Bone, Brush, Clay, CrossSection, Cuts, Expression, Eye, Field, Finish, Follow, Form,
    Head, HeadMap, Joint, JointId, Mask, Mouth, PaintBlend, Part, Places, Plate, Pose, Root, Scar,
    Spread, Stiff, TaperedCapsule, Tug, Turning, Vec2, Vec3, Web, Within,
};
use std::sync::atomic::AtomicBool;

use flesh_mesh::{
    Bend, Coats, Density, Hold, Inside, Layer, Model, Role, Shape, StripBone, StripMesh, Strips,
    Surface, Texture, Tint, bake, write_fbx, write_obj,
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

/// A body with two arms, one of which ends in two claws.
fn creature() -> Armature {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.03);
    let mut body = Armature::new("hips", joint(0.0, 0.0, 0.0, 0.14));
    let grow = |body: &mut Armature, from: JointId, name: &str, joint| {
        body.grow(from, name.to_owned(), joint, Bone::default())
    };
    let chest = grow(
        &mut body,
        Armature::ROOT,
        "chest",
        joint(0.0, 0.5, 0.0, 0.15),
    );
    for (side, x) in [("left", 1.0), ("right", -1.0)] {
        let elbow = joint(0.4 * x, 0.45, 0.0, 0.06);
        let elbow = grow(&mut body, chest, &format!("elbow_{side}"), elbow);
        let hand = joint(0.6 * x, 0.2, 0.1, 0.04);
        let hand = grow(&mut body, elbow, &format!("hand_{side}"), hand);
        if x > 0.0 {
            for (claw, z) in [("front", 0.2), ("back", 0.02)] {
                grow(&mut body, hand, claw, joint(0.68, 0.06, z, 0.003));
            }
        }
    }
    body
}

/// Whether a joint goes along with another.
fn is_beyond(model: &Model, mut joint: usize, from: usize) -> bool {
    while joint != from {
        let Some(parent) = model.joints[joint].parent else {
            return false;
        };
        joint = parent;
    }
    true
}

fn model() -> Model {
    let armature = creature();
    Model::new("creature", &armature, &armature.compile().unwrap()).unwrap()
}

#[test]
fn every_version_is_closed_and_all_quads_face_out() {
    let armature = creature();
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    assert_eq!(model.notices, [""; 0]);
    let sizes = model.sizes();
    assert_eq!([sizes[1] * 4, sizes[2] * 16], [sizes[0]; 2]);
    for (version, shape) in model.pieces[0].versions.iter().enumerate() {
        let mesh = &shape.mesh;
        let mut sides = HashMap::new();
        let mut edges = vec![0; mesh.points.len()];
        for quad in &mesh.quads {
            for k in 0..4 {
                *sides.entry((quad[k], quad[(k + 1) % 4])).or_insert(0) += 1;
                edges[quad[k] as usize] += 1;
            }
            let [a, b, c, d] = quad.map(|i| mesh.points[i as usize]);
            let out: Vec3 = quad.iter().map(|i| shape.normals[*i as usize]).sum();
            assert!((c - a).cross(d - b).dot(out) > 0.0, "a folded quad at {a}");
        }
        for ((a, b), count) in &sides {
            assert_eq!((*count, sides.get(&(*b, *a))), (1, Some(&1)));
        }
        // A sphere, however many limbs it has.
        let round = mesh.points.len() + mesh.quads.len() - sides.len() / 2;
        assert_eq!(round, 2);
        // Four edges meet nearly everywhere, except where small quads lead to large ones.
        // Those are the same few places in all versions.
        let poles = edges.iter().filter(|count| **count != 4).count();
        assert!(poles * 50 < sizes[0], "{poles} poles in version {version}");
        // All of it is on the surface, except that the sharp forks between limbs are rounded off
        // by a part of a quad.
        let mut longest = vec![0.0f32; mesh.points.len()];
        for (a, b) in sides.keys() {
            let [p, q] = [a, b].map(|i| mesh.points[*i as usize]);
            longest[*a as usize] = longest[*a as usize].max(p.distance(q));
        }
        let off = mesh.points.iter().map(|p| field.whole_skin(*p).abs());
        let off: Vec<f32> = off.collect();
        for (off, longest) in off.iter().zip(&longest) {
            assert!(
                *off < 1e-3 || *off < 0.5 * longest,
                "{off} in version {version}"
            );
        }
        let rounded = off.iter().filter(|off| **off >= 1e-3).count();
        assert!(rounded * 100 < off.len(), "{rounded} in version {version}");
    }
}

/// Its name, its parent and how it is turned.
type Rigged<'a> = (&'a str, Option<usize>, [i32; 4]);

/// What an animation needs to find again.
fn rig(model: &Model) -> (Vec<Rigged<'_>>, Vec<&str>) {
    let joints = model.joints.iter().map(|joint| {
        let turn = joint.turn.to_array().map(|x| (x * 1e4).round() as i32);
        (&*joint.name, joint.parent, turn)
    });
    let shapes = model.bends.iter().map(|bend| &*bend.name);
    (joints.collect(), shapes.collect())
}

#[test]
fn all_variants_of_a_creature_have_the_same_rig() {
    let original = creature();
    let variant = |[bend, size]: [f32; 2]| {
        let mut armature = original.clone();
        for (id, position) in original.joints(&Pose::default()) {
            let radius = original.joint_at_rest(id).radius;
            armature.set_radius(id, radius * size);
            let side = position.x.signum() * position.x.abs().min(0.4);
            let up = Vec3::new(0.0, bend * side.abs(), 0.3 * bend * side.abs());
            armature.move_joint(&Pose::default(), id, position + up, Follow::Nothing);
        }
        armature
    };
    let ends = [[-1.2, 0.5], [1.2, 1.6]].map(variant);
    let models = ends.each_ref().map(|armature| {
        let field = armature.compile().unwrap();
        Model::variant("creature", armature, Some(&original), &field).unwrap()
    });
    assert_eq!(rig(&models[0]), rig(&models[1]));
    let field = original.compile().unwrap();
    let base = Model::variant("creature", &original, Some(&original), &field).unwrap();
    assert_eq!(rig(&base), rig(&models[0]));
    // The bones really are somewhere else.
    let elbow = |model: &Model| {
        let elbow = model.joints.iter().find(|joint| joint.name == "elbow_left");
        elbow.unwrap().position
    };
    assert!(elbow(&models[0]).distance(elbow(&models[1])) > 0.5);
    // By themselves they are all different.
    let alone = Model::new("creature", &ends[0], &ends[0].compile().unwrap()).unwrap();
    assert_ne!(rig(&alone), rig(&base));
}

#[test]
fn a_bent_bone_is_still_one_bone() {
    let straight = model();
    let mut armature = creature();
    let hand = armature.find("hand_left").unwrap();
    armature.set_bow(hand, Vec2::new(0.0, 0.2));
    let field = armature.compile().unwrap();
    let bent = Model::new("creature", &armature, &field).unwrap();
    assert_eq!(rig(&bent), rig(&straight));
    let middle = field.part("hand_left").unwrap().posed.middle(0.5);
    let straight = armature.joint_at_rest(armature.parent_of(hand).unwrap());
    let straight = straight
        .position
        .midpoint(armature.joint_at_rest(hand).position);
    assert!(middle.distance(straight) > 0.05);
    let mesh = &bent.pieces[0].versions[0].mesh;
    let near = |p: Vec3| {
        let away = mesh.points.iter().map(|q| p.distance(*q));
        away.fold(f32::INFINITY, f32::min)
    };
    let thick = field.part("hand_left").unwrap().posed.radius(0.5);
    assert!(
        (near(middle) - thick).abs() < 0.3 * thick,
        "{}",
        near(middle)
    );
    let off = mesh.points.iter().map(|p| field.whole_skin(*p).abs());
    let off = off.filter(|off| *off > 2e-3).count();
    assert!(off * 100 < mesh.points.len(), "{off}");
}

/// A body with the same thin feeler on both sides, and two thick fingers on each that
/// press together.
fn mirrored() -> Armature {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.02);
    let mut body = Armature::new("hips", joint(0.0, 0.0, 0.0, 0.12));
    let mut grow =
        |from: JointId, name: String, joint| body.grow(from, name, joint, Bone::default());
    let chest = grow(Armature::ROOT, "chest".into(), joint(0.0, 0.5, 0.0, 0.14));
    for (side, x) in [("left", 1.0), ("right", -1.0)] {
        let tip = joint(0.2 * x, 0.95, 0.1, 0.004);
        grow(chest, format!("feeler_{side}"), tip);
        let hand = joint(0.5 * x, 0.35, 0.0, 0.05);
        let hand = grow(chest, format!("hand_{side}"), hand);
        for (finger, z) in [("front", 0.045), ("back", -0.045)] {
            let finger = format!("{finger}_{side}");
            grow(hand, finger, joint(0.7 * x, 0.2, z, 0.04));
        }
    }
    body
}

#[test]
fn both_sides_have_the_same_quads() {
    let armature = mirrored();
    let model = Model::new("creature", &armature, &armature.compile().unwrap()).unwrap();
    for shape in &model.pieces[0].versions {
        let key = |p: Vec3| p.to_array().map(|v| (v * 1e5).round() as i32);
        let points = &shape.mesh.points;
        let places: HashMap<_, _> = (0..).zip(points).map(|(i, p)| (key(*p), i)).collect();
        let twin = |i: u32| {
            let p = points[i as usize];
            places[&key(Vec3::new(-p.x, p.y, p.z))]
        };
        let sorted = |mut quad: [u32; 4]| {
            quad.sort_unstable();
            quad
        };
        let quads: std::collections::HashSet<_> =
            shape.mesh.quads.iter().map(|quad| sorted(*quad)).collect();
        for quad in &shape.mesh.quads {
            assert!(quads.contains(&sorted(quad.map(twin))));
        }
    }
}

#[test]
fn feelers_are_not_lost() {
    let armature = mirrored();
    let model = Model::new("creature", &armature, &armature.compile().unwrap()).unwrap();
    for shape in &model.pieces[0].versions {
        let top = shape.mesh.points.iter().map(|p| p.y).fold(0.0, f32::max);
        assert!(top > 0.93, "ends at {top}");
    }
}

#[test]
fn a_head_stays_on_however_small_its_teeth_are() {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.02);
    let mut body = Armature::new("hips", joint(0.0, 0.0, 0.0, 0.15));
    let mut grow =
        |from: JointId, name: String, joint| body.grow(from, name, joint, Bone::default());
    let back = grow(Armature::ROOT, "tail".into(), joint(0.0, 0.0, -1.2, 0.05));
    grow(back, "end".into(), joint(0.0, 0.1, -1.6, 0.03));
    let neck = grow(Armature::ROOT, "neck".into(), joint(0.0, 0.5, 0.2, 0.06));
    let head = grow(neck, "head".into(), joint(0.0, 0.55, 0.35, 0.05));
    for i in 0..3 {
        for (side, x) in [("left", 1.0), ("right", -1.0)] {
            let tooth = joint(0.03 * x, 0.46, 0.31 + 0.03 * i as f32, 0.004);
            grow(head, format!("tooth{i}_{side}"), tooth);
        }
    }
    let field = body.compile().unwrap();
    let model = Model::new("creature", &body, &field).unwrap();
    for shape in &model.pieces[0].versions {
        let points = shape.mesh.points.iter();
        let nearest = points.map(|p| p.distance(Vec3::new(0.0, 0.55, 0.40)));
        let nearest = nearest.fold(1.0, f32::min);
        assert!(nearest < 0.05, "the head is {nearest} m away");
    }
}

#[test]
fn plates_keep_their_shape_even_around_a_hole() {
    let mut armature = creature();
    let flesh = armature.compile().unwrap();
    let ring = |far: f32| -> Vec<Vec3> {
        let around = (0..24).map(|i| (i as f32 * std::f32::consts::TAU / 24.0).sin_cos());
        around
            .map(|(sin, cos)| {
                Surface::skin(&flesh).settle(Vec3::new(far * cos, 0.25 + 1.4 * far * sin, 0.2))
            })
            .collect()
    };
    let mut plate = Plate::drawn("shell", &flesh, &ring(0.08)).unwrap();
    plate.dome = 0.5;
    let mut holed = plate.clone();
    holed.name = "holed".into();
    let hole = Plate::drawn("hole", &flesh, &ring(0.03)).unwrap();
    holed.holes = vec![holed.outline.len()];
    holed.outline.extend(hole.outline);
    armature.add_plate(plate);
    armature.add_plate(holed);
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    assert_eq!(model.notices, [""; 0]);
    for (name, round) in [("shell", 2), ("holed", 0)] {
        let piece = model.pieces.iter().find(|piece| piece.name == name);
        let plate = field.plates().iter().find(|p| &*p.name == name).unwrap();
        for shape in &piece.unwrap().versions {
            let mesh = &shape.mesh;
            for p in &mesh.points {
                assert!(plate.distance(*p).abs() < 0.1 * plate.thickness);
            }
            let mut sides = HashMap::new();
            for quad in &mesh.quads {
                for k in 0..4 {
                    *sides.entry((quad[k], quad[(k + 1) % 4])).or_insert(0) += 1;
                }
                let [a, b, c, d] = quad.map(|i| mesh.points[i as usize]);
                let out: Vec3 = quad.iter().map(|i| shape.normals[*i as usize]).sum();
                assert!((c - a).cross(d - b).dot(out) > 0.0, "a folded quad at {a}");
            }
            for ((a, b), count) in &sides {
                assert_eq!((*count, sides.get(&(*b, *a))), (1, Some(&1)));
            }
            let count = mesh.points.len() + mesh.quads.len();
            assert_eq!(count - sides.len() / 2, round);
        }
    }
}

#[test]
fn muscles_bulge_when_a_joint_bends() {
    let joint = |y, radius| Joint::new(Vec3::new(0.0, y, 0.0), radius, 0.03);
    let mut arm = Armature::new("shoulder", joint(0.0, 0.07));
    let mut from = Armature::ROOT;
    let mut grow = |name: &str, joint| {
        from = arm.grow(from, name.to_owned(), joint, Bone::default());
        from
    };
    let belly = grow("biceps", joint(0.18, 0.075));
    let elbow = grow("elbow", joint(0.36, 0.05));
    let wrist = grow("wrist", joint(0.7, 0.035));
    arm.add_muscle(belly, wrist, 2.0);
    let model = Model::new("arm", &arm, &arm.compile().unwrap()).unwrap();
    let bend = model.bends.iter().find(|bend| bend.name == "elbow_bend");
    let bend = bend.unwrap();
    let mut pose = Pose::default();
    pose.bend(elbow, bend.turn);
    let posed = arm.compile_posed(&pose).unwrap();
    let pivot = model.joints[bend.joints[0]].position;
    for (shape, moves) in model.pieces[0].versions.iter().zip(&bend.moves) {
        // As a game engine does it: the shape first, then the bones.
        let bent = |points: &[Vec3]| -> Vec<f32> {
            let away = points.iter().zip(&shape.weights).map(|(p, shares)| {
                let along = shares
                    .iter()
                    .filter(|(joint, _)| is_beyond(&model, *joint, bend.joints[0]));
                let share: f32 = along.map(|(_, share)| share).sum();
                let turned = pivot + bend.turn * (*p - pivot);
                posed.whole_skin(p.lerp(turned, share)).abs()
            });
            let mut away: Vec<f32> = away.collect();
            away.sort_by(f32::total_cmp);
            away
        };
        let mut points = shape.mesh.points.clone();
        let before = bent(&points);
        for (i, way, _) in moves {
            points[*i as usize] += *way;
        }
        let after = bent(&points);
        // What is deep in the crease stays inside.
        let most = points.len() * 9 / 10;
        assert!(before[most] > 0.004, "{}", before[most]);
        assert!(after[most] < 0.001, "{}", after[most]);
    }
}

fn with_a_mouth(mouth: Mouth) -> Armature {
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
        mouth: Some(mouth),
    });
    armature
}

#[test]
fn a_shut_mouth_opens_on_its_jaw() {
    let straight = Mouth::default();
    let mut wavy = straight;
    for (k, lip) in wavy.lips.iter_mut().enumerate() {
        *lip = [0.0, -0.02, -0.035, -0.02][k % 4];
    }
    wavy.bends = 9;
    [straight, wavy].into_iter().for_each(opens_on_its_jaw);
}

#[test]
fn skin_that_a_jaw_stretches_is_a_shape_of_its_own() {
    let plain = Mouth {
        cheeks: 0.15,
        ..Mouth::default()
    };
    let folded = Mouth {
        folds: 1.0,
        ..plain
    };
    let [(plain, _), folded] = [plain, folded].map(|mouth| {
        let armature = with_a_mouth(mouth);
        let field = armature.compile().unwrap();
        (Model::new("creature", &armature, &field).unwrap(), field)
    });
    let shape = |model: &Model| {
        let mut bends = model.bends.iter();
        bends.find(|bend| bend.name == "head_stretch").cloned()
    };
    assert!(shape(&plain).is_none());
    let (model, field) = folded;
    let shape = shape(&model).unwrap();
    assert_eq!(model.joints[shape.joints[0]].name, "head_jaw");
    // It turns the way that opens the mouth.
    let head = &field.heads()[0];
    let ahead = head.posed.turn * Vec3::Z;
    let up = head.posed.turn * Vec3::Y;
    assert!((shape.turn * ahead).dot(up) < -0.5);
    let length = head.posed.length;
    let points = &model.pieces[0].versions[0].mesh.points;
    let side = head.posed.turn * Vec3::X;
    let furthest = shape.moves[0].iter().map(|(i, by, _)| {
        // Always inward.
        let from = (points[*i as usize] - head.posed.origin).dot(side);
        assert!(from * by.dot(side) <= 0.0);
        by.length() / length
    });
    let furthest = furthest.fold(0.0, f32::max);
    assert!((0.015..0.045).contains(&furthest), "{furthest}");
}

fn opens_on_its_jaw(mouth: Mouth) {
    let armature = with_a_mouth(mouth);
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let jaw = model
        .joints
        .iter()
        .position(|joint| joint.name == "head_jaw");
    let jaw = jaw.unwrap();
    assert_eq!(model.joints[model.joints[jaw].parent.unwrap()].name, "neck");
    let teeth = model.pieces.iter().find(|piece| piece.name == "head_teeth");
    let lower = teeth.unwrap().versions[0].weights.iter();
    let lower = lower.filter(|shares| shares[0].0 == jaw).count();
    assert_eq!(lower * 2, teeth.unwrap().versions[0].mesh.points.len());

    for shape in &model.pieces[0].versions {
        let quads = shape.mesh.quads.iter();
        let sides = quads.flat_map(|q| (0..4).map(|k| (q[k], q[(k + 1) % 4])));
        let sides: std::collections::HashSet<_> = sides.collect();
        assert_eq!(sides.len(), 4 * shape.mesh.quads.len());
        assert!(sides.iter().all(|(a, b)| sides.contains(&(*b, *a))));
        // One piece without handles, however the mouth was sewn in.
        let points = shape.mesh.points.len() + shape.mesh.quads.len();
        assert_eq!(points - sides.len() / 2, 2);
    }

    // Shut lips meet all along their line, also where that bends.
    let shape = &model.pieces[0].versions[0];
    let full = field.without_openings();
    let head = &field.heads()[0];
    let mut nearest = [[f32::INFINITY; 8]; 2];
    for (p, shares) in shape.mesh.points.iter().zip(&shape.weights) {
        let [ahead, above] = mouth.from_lips(head.inside(*p));
        // The lower lip is tucked in a little.
        let is_outside = full.distance(*p).value > -0.007;
        if !is_outside || !(0.15..0.95).contains(&ahead) {
            continue;
        }
        let share = shares.iter().find(|(joint, _)| *joint == jaw);
        let lip = usize::from(share.is_some_and(|share| share.1 > 0.5));
        let place = &mut nearest[lip][((ahead - 0.15) * 10.0) as usize];
        *place = place.min(above.abs() * head.posed.length);
    }
    for away in nearest.as_flattened() {
        assert!(*away < 0.004, "{nearest:?}");
    }

    // Opened with the bone, no quad of the skin spans the mouth.
    let axis = model.joints[jaw].turn * Vec3::X;
    let turn = flesh_kernel::Quat::from_axis_angle(axis, 0.5);
    let pivot = model.joints[jaw].position;
    let points = shape.mesh.points.iter().zip(&shape.weights);
    let open: Vec<Vec3> = points
        .map(|(p, shares)| {
            let share = shares.iter().find(|(joint, _)| *joint == jaw);
            p.lerp(pivot + turn * (*p - pivot), share.map_or(0.0, |s| s.1))
        })
        .collect();
    let sides = shape.mesh.quads.iter().flat_map(|q| {
        let ends = [(q[0], q[1]), (q[1], q[2])];
        ends.map(|(a, b)| open[a as usize].distance(open[b as usize]))
    });
    let longest = sides.fold(0.0, f32::max);
    assert!(longest < 0.04, "{longest}");

    // Skin that stretches for it has enough pixels for that.
    let area = |[a, b, c, d]: [Vec3; 4]| 0.5 * (c - a).cross(d - b).length();
    let quads = shape.mesh.quads.iter().zip(&shape.uvs);
    let mut pixels: Vec<[f32; 3]> = quads
        .map(|(quad, corners)| {
            let shut = area(quad.map(|i| shape.mesh.points[i as usize]));
            let open = area(quad.map(|i| open[i as usize]));
            let flat = area(corners.map(|p| p.extend(0.0)));
            [(flat / open).sqrt(), open / shut, open]
        })
        .collect();
    pixels.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let usual = pixels[pixels.len() / 2][0];
    let stretched = pixels.iter().filter(|[_, more, _]| *more > 2.0);
    let sum = |poor: bool| -> f32 {
        let some = stretched.clone().filter(|p| !poor || p[0] < 0.5 * usual);
        some.map(|[.., open]| open).sum()
    };
    assert!(
        sum(true) < 0.05 * sum(false),
        "{} of {}",
        sum(true),
        sum(false)
    );

    // Blender keeps normals as they are to the skin. Engines turn them with the joints, so
    // for those it takes others to look right with an open mouth.
    let normals = |points: &[Vec3]| {
        let mut normals = vec![Vec3::ZERO; points.len()];
        for quad in &shape.mesh.quads {
            let [a, b, c, d] = quad.map(|i| points[i as usize]);
            for i in quad {
                normals[*i as usize] += (c - a).cross(d - b);
            }
        }
        normals
    };
    let (shut, wide) = (normals(&shape.mesh.points), normals(&open));
    let engine = model.for_unreal(None);
    let engine = &engine.pieces[0].versions[0].normals;
    let jaw_share = |i: usize| {
        let share = shape.weights[i].iter().find(|(joint, _)| *joint == jaw);
        share.map_or(0.0, |s| s.1)
    };
    let mixed = (0..open.len()).filter(|i| (0.1..0.9).contains(&jaw_share(*i)));
    let off = mixed.map(|i| {
        let turned = |n: Vec3| n.lerp(turn * n, jaw_share(i)).normalize();
        let up = engine[i];
        let up = Vec3::new(up.x, up.z, -up.y);
        Vec3::new(
            shape.normals[i].angle_between(shut[i]),
            turned(up).angle_between(wide[i]),
            turned(shape.normals[i]).angle_between(wide[i]),
        )
    });
    let off: Vec<Vec3> = off.collect();
    let off = off.iter().sum::<Vec3>() / off.len() as f32;
    assert!(off.x < 0.02 && off.y < 0.8 * off.z, "{off}");

    // Textures are made with an open mouth, and the jaw must not end up crooked for that.
    const SIDE: usize = 256;
    let textures = baked(&model, [], &[], SIDE);
    let is_normal = |t: &&Texture| t.kind == flesh_mesh::Kind::Skin && t.shows == "normal";
    let normals = textures.iter().find(is_normal).unwrap();
    let mut tilts = Vec::new();
    for (quad, corners) in shape.mesh.quads.iter().zip(&shape.uvs) {
        if quad.iter().all(|i| jaw_share(*i as usize) > 0.98) {
            let at = SIDE as f32 * corners.iter().sum::<Vec2>() / 4.0;
            let at = 3 * ((SIDE - 1 - at.y as usize) * SIDE + at.x as usize);
            let way = [0, 1, 2].map(|k| f32::from(normals.pixels[at + k]) / 127.5 - 1.0);
            tilts.push(Vec3::from(way).angle_between(Vec3::Z));
        }
    }
    tilts.sort_by(f32::total_cmp);
    assert!(tilts[tilts.len() / 2] < 0.15);
}

/// The jaw of a head without a neck was opened into the chest for its mesh, and shutting it
/// tore the skin there.
#[test]
fn a_jaw_right_above_the_chest_leaves_the_throat_smooth() {
    let joint = |y, z, radius| Joint::new(Vec3::new(0.0, y, z), radius, 0.02);
    let mut armature = Armature::new("chest", joint(0.0, 0.0, 0.17));
    let skull = joint(0.215, -0.02, 0.05);
    let skull = armature.grow(Armature::ROOT, "skull", skull, Bone::default());
    armature.grow(skull, "nose", joint(0.215, 0.23, 0.03), Bone::default());
    armature.add_head(Head {
        name: "head".into(),
        home: "nose".into(),
        map: deer_map(),
        overhang: Head::OVERHANG,
        up: Vec3::Y,
        softness: 0.1,
        mouth: Some(Mouth::default()),
    });
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let shape = &model.pieces[0].versions[0];
    let is_torn = |quad: &&[u32; 4]| {
        let [a, b, c, d] = quad.map(|i| shape.mesh.points[i as usize]);
        let faces = (c - a).cross(d - b).normalize_or_zero();
        let normal: Vec3 = quad.iter().map(|i| shape.normals[*i as usize]).sum();
        faces.dot(normal.normalize_or_zero()) < 0.5
    };
    // What is inside of the shut mouth is squashed flat, and nobody sees it.
    let shut = field.without_openings();
    let is_seen = |quad: &&[u32; 4]| {
        let middle = quad
            .iter()
            .map(|i| shape.mesh.points[*i as usize])
            .sum::<Vec3>()
            * 0.25;
        shut.distance(middle).value > -1e-3
    };
    let torn = shape.mesh.quads.iter().filter(is_torn).filter(is_seen);
    // By area, since small quads along the lips are squashed to less than anyone can see.
    let area = |quad: &[u32; 4]| {
        let [a, b, c, d] = quad.map(|i| shape.mesh.points[i as usize]);
        0.5 * (c - a).cross(d - b).length()
    };
    let torn = torn.map(area).sum::<f32>() * 1e6;
    assert!(torn < 2.0, "{torn} mm² of skin are torn");
}

#[test]
fn what_is_sculpted_stays_when_a_joint_bends() {
    let armature = creature();
    let mut field = armature.compile().unwrap();
    let mut clay = Clay::new(field.clone());
    for _ in 0..4 {
        let mut lump = Scar::sculpting(Brush::Clay, 0.08, 1.0);
        lump.extend(clay.bind(Surface::skin(&field).settle(Vec3::new(0.0, 0.2, 0.2))));
        clay.add(&[lump]);
    }
    let high = clay.high();
    assert!(high > 0.01, "{high}");
    field.set_clay(Some(Arc::new(clay)));

    let model = Model::new("creature", &armature, &field).unwrap();
    let points = &model.pieces[0].versions[0].mesh.points;
    let bends = model.bends.iter();
    let mut bends = bends.filter(|bend| bend.name.starts_with("hand_"));
    let bend = bends.next().unwrap();
    assert!(!bend.moves[0].is_empty());
    for (i, way, _) in &bend.moves[0] {
        let p = points[*i as usize];
        assert!(
            p.x.abs() > 0.2,
            "{p} on the belly goes {way} when a hand bends"
        );
    }
}

/// The sides of a vein face every way, which must not send its points all over the bent skin.
#[test]
fn a_thin_ridge_stays_whole_when_a_joint_bends() {
    let joint = |y, radius| Joint::new(Vec3::new(0.0, y, 0.0), radius, 0.02);
    let mut trunk = Armature::new("hips", joint(0.0, 0.15));
    let waist = trunk.grow(Armature::ROOT, "waist", joint(0.3, 0.12), Bone::default());
    trunk.grow(waist, "chest", joint(0.6, 0.15), Bone::default());
    let mut field = trunk.compile().unwrap();
    let mut clay = Clay::new(field.clone());
    for x in [-0.06, 0.0, 0.06] {
        let mut vein = Scar::sculpting(Brush::Clay, 0.012, 1.0);
        for i in 0..=60 {
            let near = Vec3::new(x, 0.1 + 0.4 * i as f32 / 60.0, 0.13);
            vein.extend(clay.bind(Surface::skin(&field).settle(near)));
        }
        clay.add(&[vein]);
    }
    field.set_clay(Some(Arc::new(clay)));

    let model = Model::new("trunk", &trunk, &field).unwrap();
    let bends = model.bends.iter();
    let bends: Vec<&Bend> = bends
        .filter(|bend| bend.name.starts_with("waist"))
        .collect();
    assert!(!bends.is_empty());
    for bend in bends {
        let torn = torn_sides(&model, bend);
        assert!(torn < 1000, "{torn} sides are torn by {}", bend.name);
    }
}

/// How many sides of quads get more than five times as long, each counted twice.
fn torn_sides(model: &Model, bend: &Bend) -> usize {
    let skin = &model.pieces[0].versions[0].mesh;
    let mut ways = vec![Vec3::ZERO; skin.points.len()];
    for (i, way, _) in &bend.moves[0] {
        ways[*i as usize] = *way;
    }
    let sides = skin
        .quads
        .iter()
        .flat_map(|quad| (0..4).map(|k| [quad[k], quad[(k + 1) % 4]].map(|i| i as usize)));
    let is_torn = |[a, b]: &[usize; 2]| {
        ways[*a].distance(ways[*b]) > 5.0 * skin.points[*a].distance(skin.points[*b])
    };
    sides.filter(is_torn).count()
}

/// A small knob on a thick limb ends up inside of the belly, where there is no skin to go to.
#[test]
fn skin_that_a_bend_buries_does_not_crumple() {
    let joint = |y, radius| Joint::new(Vec3::new(0.0, y, 0.0), radius, 0.02);
    let mut trunk = Armature::new("hips", joint(0.0, 0.4));
    let waist = trunk.grow(Armature::ROOT, "waist", joint(0.35, 0.1), Bone::default());
    let chest = trunk.grow(waist, "chest", joint(0.46, 0.05), Bone::default());
    trunk.grow(chest, "tip", joint(0.55, 0.02), Bone::default());
    let model = Model::new("trunk", &trunk, &trunk.compile().unwrap()).unwrap();
    for bend in &model.bends {
        let torn = torn_sides(&model, bend);
        assert!(torn < 200, "{torn} sides are torn by {}", bend.name);
    }
}

#[test]
fn a_twisted_hand_wrings_the_forearm() {
    let joint = |x, radius| Joint::new(Vec3::new(x, 0.0, 0.0), radius, 0.02);
    let mut arm = Armature::new("shoulder", joint(0.0, 0.06));
    // Flat, or there would be nothing to see.
    let flat = Bone {
        sections: [CrossSection::new(1.8, 0.0, 0.0); 2],
        ..Bone::default()
    };
    let mut grow = |from, name: &str, joint| arm.grow(from, name.to_owned(), joint, flat.clone());
    let elbow = grow(Armature::ROOT, "elbow", joint(0.3, 0.05));
    let hand = grow(elbow, "hand_left", joint(0.65, 0.04));
    grow(hand, "fingers", joint(0.8, 0.03));
    let model = Model::new("arm", &arm, &arm.compile().unwrap()).unwrap();
    let place = |name: &str| model.joints.iter().position(|joint| joint.name == name);
    let ends = ["hand_twist1_left", "hand_twist2_left"].map(|name| place(name).unwrap());
    let mut twists = model.twists.iter();
    let twist = twists.find(|twist| Some(twist.joint) == place("hand_left"));
    let twist = twist.unwrap();
    assert_eq!(twist.along, [(ends[0], 0.5), (ends[1], 1.0)]);
    assert!(twist.turn.angle_between(flesh_kernel::Quat::IDENTITY) > 1.5);

    let mut pose = Pose::default();
    pose.bend(hand, twist.turn);
    let posed = arm.compile_posed(&pose).unwrap();
    // How far the skin is from where the app has it, if a game engine turns these joints.
    let away = |turned: &[(usize, f32)]| {
        let shape = &model.pieces[0].versions[0];
        let points = shape.mesh.points.iter().zip(&shape.weights);
        let away = points.map(|(p, shares)| {
            let there = shares.iter().map(|(joint, share)| {
                // Beyond the hand there is nothing that turns by itself.
                let is_hand = *joint == twist.joint || Some(*joint) == place("fingers");
                let mut turned = turned.iter().filter(|(other, _)| other == joint);
                let part = turned.next().map_or(0.0, |(_, part)| *part);
                let part = if is_hand { 1.0 } else { part };
                let turn = flesh_kernel::Quat::IDENTITY.slerp(twist.turn, part);
                *share * (turn * *p)
            });
            posed.whole_skin(there.sum()).abs()
        });
        away.fold(0.0, f32::max)
    };
    let (alone, along) = (away(&[]), away(&twist.along));
    assert!(alone > 0.015, "{alone}");
    assert!(along < 0.3 * alone, "{along} instead of {alone}");
}

#[test]
fn what_is_sculpted_on_a_plate_comes_along() {
    // Wherever the points of the coarsest version happen to end up.
    for nudge in [-0.004, 0.0, 0.001] {
        sculpted_plate_comes_along(nudge);
    }
}

fn sculpted_plate_comes_along(nudge: f32) {
    let mut armature = creature();
    let mut field = armature.compile().unwrap();
    let around = (0..24).map(|i| (i as f32 * std::f32::consts::TAU / 24.0).sin_cos());
    let ring = around.map(|(sin, cos)| Vec3::new(0.08 * cos, 0.25 + nudge + 0.11 * sin, 0.2));
    let ring: Vec<Vec3> = ring.map(|p| Surface::skin(&field).settle(p)).collect();
    armature.add_plate(Plate::drawn("shell", &field, &ring).unwrap());
    field = armature.compile().unwrap();
    let plate = &field.plates()[0];
    let mut clay = Clay::on_plate(plate);
    for _ in 0..6 {
        let mut lump = Scar::sculpting(Brush::Clay, 0.4 * plate.radius, 1.0);
        for k in -3..=3 {
            let at = Vec3::new(k as f32 * 0.05 * plate.radius, 0.0, 0.0);
            lump.extend(clay.bind(plate.on_sheet(at)));
        }
        clay.add(&[lump]);
    }
    let (plate, high) = (plate.clone(), clay.high());
    assert!(high > 0.5 * plate.thickness, "{high}");
    field.set_shells(&[Arc::new(clay)]);

    let model = Model::new("creature", &armature, &field).unwrap();
    let piece = model.pieces.iter().find(|piece| piece.name == "shell");
    for shape in &piece.unwrap().versions {
        let points = &shape.mesh.points;
        for p in points {
            let away = p.distance(Surface::plate(&field, 0).settle(*p));
            assert!(away < 1e-3, "{away}");
        }
        let top = points.iter().map(|p| plate.distance(*p));
        assert!(top.fold(0.0, f32::max) > 0.7 * high);
        for quad in &shape.mesh.quads {
            let [a, b, c, d] = quad.map(|i| points[i as usize]);
            let out: Vec3 = quad.iter().map(|i| shape.normals[*i as usize]).sum();
            assert!((c - a).cross(d - b).dot(out) > 0.0, "a folded quad at {a}");
        }
    }
}

#[test]
fn every_quad_has_its_own_place_in_the_textures() {
    let mut armature = creature();
    let flesh = armature.compile().unwrap();
    let around = (0..24).map(|i| (i as f32 * std::f32::consts::TAU / 24.0).sin_cos());
    let ring = around.map(|(sin, cos)| Vec3::new(0.08 * cos, 0.25 + 0.11 * sin, 0.2));
    let ring: Vec<Vec3> = ring.map(|p| Surface::skin(&flesh).settle(p)).collect();
    armature.add_plate(Plate::drawn("shell", &flesh, &ring).unwrap());
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    for piece in &model.pieces {
        for shape in &piece.versions {
            const SIDE: f32 = 8000.0;
            assert_eq!(shape.uvs.len(), shape.mesh.quads.len());
            let mut taken = HashMap::new();
            let mut twice = 0;
            let mut scales = Vec::new();
            for (quad, corners) in shape.mesh.quads.iter().zip(&shape.uvs) {
                let [a, b, c, d] = *corners;
                assert!(
                    corners
                        .iter()
                        .all(|p| p.min_element() > 0.0 && p.max_element() < 1.0)
                );
                let flat = 0.5 * (c - a).perp_dot(d - b);
                assert!(flat > 0.0, "a quad of {} lies face down", piece.name);
                // Its middle has to be free, and so have places near its corners.
                let middle = (a + b + c + d) * 0.25;
                for corner in [a, b, c, d] {
                    let at = (middle.lerp(corner, 0.5) * SIDE).as_ivec2();
                    let other = taken.insert(at, quad);
                    twice += usize::from(other.is_some_and(|other| other != quad));
                }
                let [a, b, c, d] = quad.map(|i| shape.mesh.points[i as usize]);
                scales.push(flat / (0.5 * (c - a).cross(d - b).length()));
            }
            assert!(twice * 50 < taken.len(), "{twice} of {}", taken.len());
            scales.sort_by(f32::total_cmp);
            let [low, high] =
                [0.05, 0.95].map(|part| scales[(part * scales.len() as f32) as usize]);
            assert!(high < 2.5 * low, "{} from {low} to {high}", piece.name);
        }
        // Lighter versions use the same places.
        let corners = |shape: &flesh_mesh::Shape| -> Vec<_> {
            let corners = shape.uvs.iter().flatten();
            corners.map(|p| (*p * 1e4).round().as_ivec2()).collect()
        };
        let finest: std::collections::HashSet<_> =
            corners(&piece.versions[0]).into_iter().collect();
        assert!(
            corners(&piece.versions[2])
                .iter()
                .all(|p| finest.contains(p))
        );
    }
}

/// Where limbs overlap, as in a palm, the skin must not jump from one bone to another, or it
/// tears when a joint bends.
#[test]
fn overlapping_limbs_share_their_skin_evenly() {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.01);
    let mut arm = Armature::new("arm", joint(0.0, 0.0, 0.0, 0.06));
    let mut at = Armature::ROOT;
    for (i, x) in [0.2, 0.3, 0.38].into_iter().enumerate() {
        at = arm.grow(
            at,
            format!("arm.{i}"),
            joint(x, 0.0, 0.0, 0.05),
            Bone::default(),
        );
        if i == 0 {
            continue;
        }
        for (k, z) in [-0.05, -0.015, 0.02, 0.055].into_iter().enumerate() {
            let name = format!("palm{i}{k}");
            let from = arm.grow(
                at,
                name.clone(),
                joint(0.42, 0.01, z, 0.022),
                Bone::default(),
            );
            let end = joint(0.56, 0.0, 1.5 * z, 0.018);
            arm.grow(from, name + ".1", end, Bone::default());
        }
    }
    let model = Model::new("arm", &arm, &arm.compile().unwrap()).unwrap();
    let skin = &model.pieces[0].versions[0];
    let mut worst: f32 = 0.0;
    for quad in &skin.mesh.quads {
        for k in 0..4 {
            let ends = [quad[k], quad[(k + 1) % 4]].map(|i| i as usize);
            let [a, b] = ends.map(|i| skin.mesh.points[i]);
            // Between two fingers there may be a single edge.
            if a.x > 0.47 {
                continue;
            }
            let [of_a, of_b] = ends.map(|i| &skin.weights[i]);
            let share = |of: &[(usize, f32)], joint: usize| {
                let own = of.iter().find(|(other, _)| *other == joint);
                own.map_or(0.0, |(_, share)| *share)
            };
            let joints = 0..model.joints.len();
            let jump: f32 = joints
                .map(|j| (share(of_a, j) - share(of_b, j)).abs())
                .sum();
            // A long edge may bridge more. Without evening out, this comes to well over 1.5.
            worst = worst.max(jump / a.distance(b).max(0.004) * 0.004);
        }
    }
    assert!(worst < 1.0, "neighbors differ by {worst}");
}

/// One set of textures is for all of them.
#[test]
fn lighter_versions_have_the_same_places_in_the_textures() {
    let body = creature();
    let model = Model::new("imp", &body, &body.compile().unwrap()).unwrap();
    let mut seen = 0;
    for piece in &model.pieces {
        let corners = |version: usize| {
            let shape = &piece.versions[version];
            let quads = shape.mesh.quads.iter().zip(&shape.uvs);
            quads.flat_map(|(quad, uvs)| {
                let points = quad.map(|i| shape.mesh.points[i as usize]);
                points.into_iter().zip(*uvs)
            })
        };
        let key = |uv: Vec2| (uv * 8192.0).round().as_ivec2();
        let finest: HashMap<_, _> = corners(0).map(|(p, uv)| (key(uv), p)).collect();
        for version in 1..piece.versions.len() {
            for (p, uv) in corners(version) {
                let same = finest.get(&key(uv));
                let same = same.unwrap_or_else(|| panic!("{}: nothing at {uv}", piece.name));
                let off = same.distance(p);
                assert!(off < 0.02, "{} {version}: {off} off", piece.name);
                seen += 1;
            }
        }
    }
    assert!(seen > 1000);
}

#[test]
fn textures_show_what_is_in_the_skin() {
    const SIDE: usize = 256;
    let armature = creature();
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    // A cut down the chest.
    let mut scar = Scar::new(0.03);
    for i in 0..12 {
        let p = Vec3::new(0.0, 0.15 + 0.02 * i as f32, 0.3);
        scar.push(&field, Surface::skin(&field).settle(p));
    }
    let bare = baked(&model, [], &[], SIDE);
    let cut = baked(&model, [&scar], &[], SIDE);
    let find = |all: &[Texture], shows: &str| -> Vec<u8> {
        let texture = all.iter().find(|texture| texture.shows == shows).unwrap();
        assert_eq!(texture.pixels.len(), SIDE * SIDE * texture.channels);
        texture.pixels.clone()
    };
    assert_eq!(cut.len(), 10);
    assert!(find(&bare, "scar").iter().all(|v| *v == 0));
    assert!(find(&cut, "scar").iter().filter(|v| **v > 200).count() > 20);
    // The body is smooth, so the bare normals point straight out nearly everywhere, and only
    // the scar changes that.
    let steep = |all: &[Texture]| {
        let normals = find(all, "normal");
        normals.chunks(3).filter(|normal| normal[2] < 235).count()
    };
    let (before, after) = (steep(&bare), steep(&cut));
    assert!(before < SIDE * SIDE / 50, "{before}");
    assert!(after > before + 20, "{before} to {after}");
    // Less light gets into it, although it is much smaller than a quad.
    let (bare, cut) = (find(&bare, "orm"), find(&cut, "orm"));
    let shaded = bare
        .iter()
        .zip(&cut)
        .step_by(3)
        .filter(|(a, b)| **a > b.saturating_add(10));
    let shaded = shaded.count();
    assert!((10..1000).contains(&shaded), "{shaded}");
}

/// Bone close under the skin stops light.
#[test]
fn buried_bone_glows_less() {
    let mut armature = creature();
    let flesh = armature.compile().unwrap();
    let around = (0..24).map(|i| (i as f32 * std::f32::consts::TAU / 24.0).sin_cos());
    let ring = around.map(|(sin, cos)| Vec3::new(0.08 * cos, 0.25 + 0.11 * sin, 0.2));
    let ring: Vec<Vec3> = ring.map(|p| Surface::skin(&flesh).settle(p)).collect();
    let mut plate = Plate::drawn("shell", &flesh, &ring).unwrap();
    plate.stretches = true;
    plate.depth = 1.0;
    armature.add_plate(plate);
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let textures = baked(&model, [], &[], 256);
    let find = |shows: &str| {
        let mut skin = textures.iter().filter(|t| t.kind == flesh_mesh::Kind::Skin);
        &skin.find(|texture| texture.shows == shows).unwrap().pixels
    };
    let (glow, bone) = (find("subsurface"), find("bone"));
    let mean = |wanted: fn(u8) -> bool| {
        let all = glow.iter().zip(bone).filter(|(_, bone)| wanted(**bone));
        let all: Vec<f32> = all.map(|(glow, _)| f32::from(*glow)).collect();
        all.iter().sum::<f32>() / all.len() as f32
    };
    let (over, beside) = (mean(|bone| bone > 200), mean(|bone| bone == 0));
    assert!(over < beside - 10.0, "{over} over bone, {beside} elsewhere");
}

/// Where flesh lies close together the shade goes into its own texture and not into the color,
/// and the shine is not the same all over.
#[test]
fn colors_have_no_shade_in_them() {
    const SIDE: usize = 512;
    // Two legs that stand close together, with a thin finger on one.
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.01);
    let mut armature = Armature::new("hips", joint(0.0, 0.0, 0.0, 0.12));
    for (name, x) in [("left", 0.09), ("right", -0.09)] {
        let knee = joint(x, -0.2, 0.0, 0.08);
        let knee = armature.grow(Armature::ROOT, name, knee, Bone::default());
        let foot = joint(x, -0.7, 0.0, 0.08);
        let foot = armature.grow(knee, format!("{name}_foot"), foot, Bone::default());
        if x > 0.0 {
            let toe = joint(x, -0.72, 0.25, 0.004);
            armature.grow(foot, "toe", toe, Bone::default());
        }
    }
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let textures = baked(&model, [], &[], SIDE);
    let find = |shows: &str| {
        let mut skin = textures.iter().filter(|t| t.kind == flesh_mesh::Kind::Skin);
        &skin.find(|texture| texture.shows == shows).unwrap().pixels
    };
    let (color, surface) = (find("color"), find("orm"));
    let (muscle, bone) = (find("muscle"), find("bone"));
    let (mut reds, mut rough) = ([Vec::new(), Vec::new()], Vec::new());
    for i in 0..SIDE * SIDE {
        // Metal, muscle and bone aside, only the shade is left to change the red.
        if muscle[i] > 0 || bone[i] > 0 || find("id")[3 * i..3 * i + 3] == [0; 3] {
            continue;
        }
        rough.push(surface[3 * i + 1]);
        match surface[3 * i] {
            ..150 => reds[0].push(f32::from(color[3 * i])),
            230.. => reds[1].push(f32::from(color[3 * i])),
            _ => {}
        }
    }
    let [dark, light] = reds.map(|reds| {
        assert!(reds.len() > 50, "only {}", reds.len());
        reds.iter().sum::<f32>() / reds.len() as f32
    });
    assert!(
        (dark - light).abs() < 2.0,
        "{dark} in the shade, {light} in the open"
    );
    rough.sort_unstable();
    let [low, high] = [rough.len() / 50, rough.len() * 49 / 50].map(|i| rough[i]);
    assert!(high - low > 30, "{low} to {high}");
    // Thin flesh glows more than thick flesh.
    let (glow, thick) = (find("subsurface"), find("thickness"));
    let mean = |thin: bool| {
        let all = glow
            .iter()
            .zip(thick)
            .zip(bone)
            .filter(|((_, thick), bone)| {
                **bone == 0
                    && if thin {
                        (1..40).contains(*thick)
                    } else {
                        **thick > 220
                    }
            });
        let all: Vec<f32> = all.map(|((glow, _), _)| f32::from(*glow)).collect();
        all.iter().sum::<f32>() / all.len() as f32
    };
    let (thin, deep) = (mean(true), mean(false));
    assert!(thin > deep + 5.0, "{thin} {deep}");
    // From behind, light comes through the toe, and mostly red.
    let through = find("translucency");
    let color = |thin: bool| {
        let all = through.chunks(3).zip(thick);
        let all = all.filter(|(_, thick)| {
            if thin {
                (1..40).contains(*thick)
            } else {
                **thick > 250
            }
        });
        let all: Vec<&[u8]> = all.map(|(color, _)| color).collect();
        assert!(all.len() > 20, "{}", all.len());
        [0, 1, 2].map(|k| all.iter().map(|c| f32::from(c[k])).sum::<f32>() / all.len() as f32)
    };
    let ([red, _, blue], dark) = (color(true), color(false));
    assert!(red > 60.0 && red > 3.0 * blue, "{red} {blue}");
    assert!(dark[0] < 10.0, "{dark:?}");
}

/// Every mask is a gray texture of its own, painted where the paint is and black elsewhere.
#[test]
fn masks_become_textures() {
    const SIDE: usize = 1024;
    let armature = creature();
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let mut stroke = Scar::painting("mist".into(), 0.12, 1.0);
    for i in 0..12 {
        let p = Vec3::new(0.0, 0.15 + 0.02 * i as f32, 0.3);
        stroke.push(&field, Surface::skin(&field).settle(p));
    }
    let strokes = [vec![stroke]];
    let masks = ["mist", "empty"].map(|name| {
        let mut mask = Mask::new(name.into(), &field);
        mask.follow(&field, &strokes);
        mask
    });
    let textures = baked(&model, strokes.iter().flatten(), &masks, SIDE);
    let find = |shows: &str| {
        let mut skin = textures.iter().filter(|t| t.kind == flesh_mesh::Kind::Skin);
        skin.find(|texture| texture.shows == shows).unwrap()
    };
    let mist = find("mask_mist");
    assert_eq!((mist.channels, mist.pixels.len()), (1, SIDE * SIDE));
    assert!(find("mask_empty").pixels.iter().all(|v| *v == 0));
    // Paint is no scar.
    assert!(find("scar").pixels.iter().all(|v| *v == 0));

    // Every corner of the mesh finds in the texture what is painted there.
    let posed = masks[0].on(&field);
    let shape = &model.pieces[0].versions[0];
    let (mut full, mut none) = (0, 0);
    for (quad, uvs) in shape.mesh.quads.iter().zip(&shape.uvs) {
        let mean: Vec3 = quad.iter().map(|i| shape.mesh.points[*i as usize]).sum();
        let at = uvs[0] + uvs[1] + uvs[2] + uvs[3];
        let [x, y] = [at.x, at.y].map(|v| ((0.25 * v * SIDE as f32) as usize).min(SIDE - 1));
        // The first row is at the top.
        let shown = mist.pixels[(SIDE - 1 - y) * SIDE + x];
        let paint = posed.at(0.25 * mean, None);
        if paint > 0.99 {
            full += 1;
            assert!(shown > 245, "{shown} at {}", 0.25 * mean);
        } else if paint == 0.0 {
            none += 1;
            assert!(shown < 10, "{shown} at {}", 0.25 * mean);
        }
    }
    assert!(full > 20 && none > 1000, "{full} {none}");
}

/// Smart materials find their places, keep off where they were wiped, and stay where they were
/// painted.
#[test]
fn materials_go_where_they_belong_by_themselves() {
    const SIDE: usize = 1024;
    let armature = creature();
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    // Both on the right arm, the first on top and the second below it.
    let on_arm = |strength: f32, up: f32| {
        let mut stroke = Scar::painting("gold".into(), 0.08, strength);
        for i in 0..12 {
            let p = Vec3::new(-0.22 - 0.01 * i as f32, 0.475 + up, 0.0);
            stroke.push(&field, Surface::skin(&field).settle(p));
        }
        vec![stroke]
    };
    let strokes = [on_arm(-1.0, 0.1), on_arm(1.0, -0.1)];
    let shape = &model.pieces[0].versions[0];
    let metal = |places: Places, strokes: &[Vec<Scar>], strength: f32| -> Vec<(Vec3, Vec3, f32)> {
        let name = "gold".into();
        let mut paint = Mask::new("gold".into(), &field);
        paint.follow(&field, strokes);
        let coats = Coats {
            painted: vec![Layer {
                blend: PaintBlend::Normal,
                clings: false,
                strength,
                paint,
                wiped: Mask::of_wiped(&field, &name, strokes),
                finish: Finish {
                    metal: 100,
                    places,
                    ..Finish::SCAR
                },
            }],
            ..Coats::default()
        };
        let all = coated(&model, [], &[], &coats, SIDE);
        let orm = all.iter().find(|texture| texture.shows == "orm").unwrap();
        let quads = shape.mesh.quads.iter().zip(&shape.uvs);
        let shown = quads.map(|(quad, uvs)| {
            let mean = |of: &[Vec3]| 0.25 * quad.iter().map(|i| of[*i as usize]).sum::<Vec3>();
            let at = uvs[0] + uvs[1] + uvs[2] + uvs[3];
            let [x, y] = [at.x, at.y].map(|v| ((0.25 * v * SIDE as f32) as usize).min(SIDE - 1));
            let pixel = 3 * ((SIDE - 1 - y) * SIDE + x);
            let out = mean(&shape.normals).normalize();
            (
                mean(&shape.mesh.points),
                out,
                f32::from(orm.pixels[pixel + 2]),
            )
        });
        shown.collect()
    };
    let mean = |all: &[(Vec3, Vec3, f32)], is_there: &dyn Fn(Vec3, Vec3) -> bool| {
        let there = all.iter().filter(|(p, out, _)| is_there(*p, *out));
        let there: Vec<f32> = there.map(|(.., metal)| *metal).collect();
        assert!(there.len() > 5, "{} quads", there.len());
        there.iter().sum::<f32>() / there.len() as f32
    };
    let top = Places {
        top: 100,
        ..Places::default()
    };
    let snow = metal(top, &strokes, 1.0);
    let on_right = |p: Vec3| (-0.31..-0.24).contains(&p.x) && p.y > 0.3;
    let [above, below] = [1.0, -1.0].map(|side: f32| {
        move |p: Vec3, out: Vec3, x: f32| {
            side * out.y > 0.93 && on_right(Vec3::new(x * p.x, p.y, p.z))
        }
    });
    let left = |p: Vec3, out: Vec3| above(p, out, -1.0);
    assert!(mean(&snow, &left) > 200.0, "{}", mean(&snow, &left));
    let under = |p: Vec3, out: Vec3| below(p, out, -1.0);
    assert!(mean(&snow, &under) < 5.0);
    let faint = metal(top, &strokes, 0.5);
    let half = mean(&faint, &left) / mean(&snow, &left);
    assert!((0.45..0.55).contains(&half), "{half}");
    // Wiped off, and painted on.
    let wiped = |p: Vec3, out: Vec3| above(p, out, 1.0);
    assert!(mean(&snow, &wiped) < 40.0, "{}", mean(&snow, &wiped));
    let painted = |p: Vec3, out: Vec3| below(p, out, 1.0);
    assert!(mean(&snow, &painted) > 200.0, "{}", mean(&snow, &painted));

    // Folds are where limbs meet, and edges at the tips of the claws.
    let [folds, edges] = [[100, 0], [0, 100]].map(|[folds, edges]| {
        let places = Places {
            folds,
            edges,
            ..Places::default()
        };
        metal(places, &[], 1.0)
    });
    let tip = |p: Vec3, _: Vec3| p.x > 0.66 && p.y < 0.1;
    let chest = |p: Vec3, out: Vec3| out.z > 0.95 && p.x.abs() < 0.05 && (0.1..0.4).contains(&p.y);
    let armpit = |p: Vec3, out: Vec3| {
        (0.13..0.2).contains(&p.x) && out.y < -0.2 && (0.3..0.48).contains(&p.y)
    };
    let all = |of: &[(Vec3, Vec3, f32)]| [mean(of, &tip), mean(of, &chest), mean(of, &armpit)];
    let ([a, b, c], [d, e, f]) = (all(&folds), all(&edges));
    assert!(c > a.max(b) + 30.0, "folds: {a} {b} {c}");
    assert!(d > e.max(f) + 100.0, "edges: {d} {e} {f}");
}

/// Scar tissue is paler and shinier than the skin around it, whether it was painted or the
/// Scar brush left it, and nothing else changes.
#[test]
fn scar_tissue_is_pale_and_shiny() {
    const SIDE: usize = 1024;
    let armature = creature();
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let on_chest = |mut stroke: Scar| {
        for i in 0..12 {
            let p = Vec3::new(0.0, 0.15 + 0.02 * i as f32, 0.3);
            stroke.push(&field, Surface::skin(&field).settle(p));
        }
        vec![vec![stroke]]
    };
    let paint = on_chest(Scar::painting("old".into(), 0.1, 1.0));
    let mut old = Mask::new("old".into(), &field);
    old.follow(&field, &paint);
    let painted = Coats {
        painted: vec![Layer {
            blend: PaintBlend::Normal,
            clings: false,
            strength: 1.0,
            paint: old,
            wiped: None,
            finish: Finish::SCAR,
        }],
        ..Coats::default()
    };
    let wounds = on_chest(Scar::sculpting(Brush::Scar, 0.1, 0.85));
    let sculpted = Coats {
        sculpted: Mask::of_scars(&field, &wounds),
        ..Coats::default()
    };
    assert!(sculpted.sculpted[0].is_some() && sculpted.sculpted[1].is_none());
    let find = |all: &[Texture], shows: &str| -> Vec<u8> {
        let texture = all.iter().find(|texture| texture.shows == shows).unwrap();
        texture.pixels.clone()
    };
    let bare = baked(&model, [], &[], SIDE);
    let [color, orm] = ["color", "orm"].map(|shows| find(&bare, shows));
    for (coats, is_sculpted) in [(painted, false), (sculpted, true)] {
        let all = coated(&model, [], &[], &coats, SIDE);
        let [pale, shiny] = ["color", "orm"].map(|shows| find(&all, shows));
        assert_eq!(find(&all, "scar").iter().any(|v| *v > 200), is_sculpted);
        // Far paler where there is a lot of it.
        let at = |i: &usize| pale[3 * i + 1] > color[3 * i + 1] + 45;
        let scarred: Vec<_> = (0..SIDE * SIDE).filter(at).collect();
        let part = scarred.len() as f32 / (SIDE * SIDE) as f32;
        assert!(scarred.len() > 500 && part < 0.1, "{part}");
        let mean = |orm: &[u8]| {
            let rough = scarred.iter().map(|i| f32::from(orm[3 * i + 1]));
            rough.sum::<f32>() / scarred.len() as f32
        };
        let (before, after) = (mean(&orm), mean(&shiny));
        assert!(after + 15.0 < before, "{before} to {after}");
        let same = pale.iter().zip(&color).filter(|(a, b)| a == b).count();
        assert!(same * 10 > 9 * color.len());
    }
}

#[test]
fn a_cut_shows_what_is_inside_and_a_dent_does_not() {
    const SIDE: usize = 1024;
    let armature = creature();
    let mut field = armature.compile().unwrap();
    let bare = Clay::new(field.clone());
    let look = |color| Finish {
        color,
        ..Finish::SCAR
    };
    let layers = vec![
        (Within::Depth(0.004), look([250, 220, 0])),
        (Within::Depth(1.0), look([0, 0, 250])),
    ];
    let mut dig = Scar::sculpting(Brush::Clay, 0.08, -1.0);
    for i in 0..8 {
        let p = Vec3::new(0.0, 0.17 + 0.015 * i as f32, 0.3);
        dig.extend(bare.bind(Surface::skin(&field).settle(p)));
    }
    let clean = field.clone();
    let mut counts = |cuts: bool| {
        let strokes = vec![vec![dig.with_cut(cuts)]; 4];
        let mut clay = bare.clone();
        clay.follow(&clean, &strokes);
        field.set_clay(Some(Arc::new(clay)));
        let model = Model::new("creature", &armature, &field).unwrap();
        let coats = Coats {
            inside: Inside {
                layers: layers.clone(),
                cuts: Cuts::new(&clean, &strokes),
            },
            ..Coats::default()
        };
        let all = coated(&model, [], &[], &coats, SIDE);
        let color = all.iter().find(|texture| texture.shows == "color").unwrap();
        let mut counts = [0, 0];
        for pixel in color.pixels.chunks(3) {
            let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
            counts[0] += usize::from(r > b + 100 && g > b + 100);
            counts[1] += usize::from(b > r + 100 && b > g + 100);
        }
        counts
    };
    assert_eq!(counts(false), [0, 0]);
    // The wall has a band of the first, and the bottom is all of the second.
    let [band, bottom] = counts(true);
    assert!(band > 50 && bottom > 2 * band, "{band} and {bottom}");
}

#[test]
fn a_cut_lays_bare_the_muscle_that_is_there() {
    const SIDE: usize = 1024;
    let joint = |x: f32| Joint::new(Vec3::new(x, 0.0, 0.0), 0.1, 0.02);
    let mut armature = Armature::new("root", joint(-0.4));
    armature.grow(Armature::ROOT, "tip", joint(0.8), Bone::default());
    let bare = armature.compile().unwrap();
    // It lies in the flesh on one half of the limb only.
    let shape = |x: f32| Vec3::new(x, 0.05, 0.0);
    let muscle = TaperedCapsule::new(
        shape(0.05),
        shape(0.3),
        0.03,
        0.03,
        Vec3::Z,
        [CrossSection::default(); 2],
    );
    let mut parts = bare.parts().to_vec();
    parts.push(Part {
        name: "belly".into(),
        rest: muscle.clone(),
        posed: muscle,
        softness: 0.01,
        detail: None,
        is_muscle: true,
        continues: false,
        is_secondary: false,
        rooting: flesh_kernel::Rooting::GoesOn,
    });
    let mut body = Field::new(parts);
    let clay = Clay::new(body.clone());
    let mut dig = Scar::sculpting(Brush::Clay, 0.05, -1.0);
    for i in 0..60 {
        let from = Vec3::new(-0.25 + 0.5 * i as f32 / 59.0, 1.0, 0.0);
        dig.extend(clay.bind(body.raycast(from, -Vec3::Y).unwrap()));
    }
    let strokes = vec![vec![dig.with_cut(true)]; 5];
    let clean = body.clone();
    let mut worn = clay;
    worn.follow(&clean, &strokes);
    body.set_clay(Some(Arc::new(worn)));
    let model = Model::new("limb", &armature, &body).unwrap();
    let look = |color| Finish {
        color,
        ..Finish::SCAR
    };
    let coats = Coats {
        inside: Inside {
            layers: vec![
                (Within::Depth(0.004), look([250, 220, 0])),
                (Within::Muscles, look([0, 250, 0])),
                (Within::Depth(1.0), look([0, 0, 250])),
            ],
            cuts: Cuts::new(&clean, &strokes),
        },
        ..Coats::default()
    };
    let all = coated(&model, [], &[], &coats, SIDE);
    let color = all.iter().find(|texture| texture.shows == "color").unwrap();
    let shape = &model.pieces[0].versions[0];
    // Which way along the limb each shows, and how often.
    let mut shown = [[0; 2]; 2];
    for (quad, uvs) in shape.mesh.quads.iter().zip(&shape.uvs) {
        let x = 0.25
            * quad
                .iter()
                .map(|i| shape.mesh.points[*i as usize].x)
                .sum::<f32>();
        let at = 0.25 * (uvs[0] + uvs[1] + uvs[2] + uvs[3]);
        let [u, v] = [at.x, at.y].map(|v| ((v * SIDE as f32) as usize).min(SIDE - 1));
        let pixel = 3 * ((SIDE - 1 - v) * SIDE + u);
        let [r, g, b] = [0, 1, 2].map(|i| i32::from(color.pixels[pixel + i]));
        let half = usize::from(x > 0.02);
        shown[0][half] += usize::from(g > r + 60 && g > b + 60);
        shown[1][half] += usize::from(b > r + 60 && b > g + 60);
    }
    let [[no_muscle, muscle], [flesh, _]] = shown;
    assert!(no_muscle == 0 && muscle > 10 && flesh > 10, "{shown:?}");
}

#[test]
fn wear_lays_bare_a_bone_that_is_close_below() {
    const SIDE: usize = 512;
    let mut armature = creature();
    let flesh = armature.compile().unwrap();
    let around = (0..24).map(|i| (i as f32 * std::f32::consts::TAU / 24.0).sin_cos());
    let ring = around.map(|(sin, cos)| Vec3::new(0.08 * cos, 0.25 + 0.11 * sin, 0.2));
    let ring: Vec<Vec3> = ring.map(|p| Surface::skin(&flesh).settle(p)).collect();
    let look = |color| Finish {
        color,
        ..Finish::SCAR
    };
    let mut white = |plate: bool| {
        if plate {
            let mut plate = Plate::drawn("shell", &flesh, &ring).unwrap();
            (plate.stretches, plate.depth) = (true, 1.0);
            armature.add_plate(plate);
        }
        let field = armature.compile().unwrap();
        let model = Model::new("creature", &armature, &field).unwrap();
        // How far below the skin it is.
        let near = field.plates().iter().map(|plate| {
            let top = field.raycast(plate.center + 2.0 * Vec3::Z, -Vec3::Z);
            top.map_or(f32::INFINITY, |p| plate.distance(p))
        });
        let near = near.fold(f32::INFINITY, f32::min);
        let coats = Coats {
            painted: vec![Layer {
                blend: PaintBlend::Normal,
                clings: false,
                strength: 1.0,
                paint: Mask::new("own".into(), &field),
                wiped: None,
                finish: Finish {
                    wears: 100,
                    places: Places {
                        top: 100,
                        bone: 100,
                        ..Places::default()
                    },
                    ..look([0, 220, 0])
                },
            }],
            inside: Inside {
                layers: vec![
                    (Within::Bones, look([250, 0, 250])),
                    (Within::Depth(0.015), look([250, 220, 0])),
                    (Within::Depth(1.0), look([0, 0, 250])),
                ],
                cuts: None,
            },
            ..Coats::default()
        };
        let all = coated(&model, [], &[], &coats, SIDE);
        let mut skin = all.iter().filter(|t| t.kind == flesh_mesh::Kind::Skin);
        let color = skin.find(|texture| texture.shows == "color").unwrap();
        let pink = color
            .pixels
            .chunks(3)
            .filter(|p| p[0] > 150 && p[2] > 150 && p[1] < 80);
        (pink.count(), near)
    };
    let (none, _) = white(false);
    let (some, near) = white(true);
    assert_eq!(none, 0);
    assert!(some > 20, "{some}, {near}");
}

#[test]
fn looks_reach_the_skin_that_swells_up_around_a_solid_limb() {
    let mut armature = creature();
    let form = Form {
        cover: 0.6,
        bulge: 0.5,
        ..Form::default()
    };
    let elbow = armature.find("elbow_left").unwrap();
    armature.set_radius(elbow, 0.12);
    armature.set_solid(elbow, 1.0, form);
    let field = armature.compile().unwrap();
    let green = Finish {
        color: [0, 250, 0],
        places: Places {
            patchy: 1,
            ..Places::default()
        },
        ..Finish::SCAR
    };
    let layer = Layer {
        blend: PaintBlend::Normal,
        clings: false,
        strength: 1.0,
        paint: Mask::new("own".into(), &field),
        wiped: None,
        finish: green,
    };
    let coats = Coats {
        painted: vec![layer],
        ..Coats::default()
    };
    let tint = Tint::new(&field, &[], &coats, 350.0, None, &AtomicBool::new(false)).unwrap();
    let on_skin = tint.bricks.iter().filter(|brick| brick.plate.is_none());
    let bricks: std::collections::HashSet<_> = on_skin.map(|brick| brick.at).collect();

    // The skin that shows, all around where the arm leaves the chest.
    let middle = Vec3::new(0.1, 0.49, 0.0);
    let (mut seen, mut raised) = (0, 0);
    for i in 0..2000 {
        let up = 1.0 - (i as f32 + 0.5) / 1000.0;
        let (sin, cos) = (2.399_963 * i as f32).sin_cos();
        let way = Vec3::new(
            cos * (1.0 - up * up).sqrt(),
            up,
            sin * (1.0 - up * up).sqrt(),
        );
        let mut p = middle + 0.4 * way;
        for _ in 0..200 {
            p -= 0.5 * field.shown_skin(p) * way;
        }
        if field.shown_skin(p).abs() > 1e-4 || field.is_hard_at(p) {
            continue;
        }
        seen += 1;
        raised += usize::from(field.whole_skin(p).abs() > 0.004);
        let at = (p / tint.side()).floor().as_ivec3().to_array();
        assert!(bricks.contains(&at), "nothing at {p}");
    }
    assert!(seen > 500 && raised > 10, "{seen} and {raised}");
}

#[test]
fn wear_shows_what_is_inside_and_buildup_fills_the_seams() {
    const SIDE: usize = 1024;
    let mut armature = creature();
    let flesh = armature.compile().unwrap();
    let around = (0..24).map(|i| (i as f32 * std::f32::consts::TAU / 24.0).sin_cos());
    let ring = around.map(|(sin, cos)| Vec3::new(0.08 * cos, 0.25 + 0.11 * sin, 0.2));
    let ring: Vec<Vec3> = ring.map(|p| Surface::skin(&flesh).settle(p)).collect();
    // It tears through the skin, and the seam shows all the same.
    armature.add_plate(Plate::drawn("shell", &flesh, &ring).unwrap());
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let look = |color| Finish {
        color,
        ..Finish::SCAR
    };
    // How many pixels of the skin are yellow, blue and green.
    let count = |finish: Finish| {
        let coats = Coats {
            painted: vec![Layer {
                blend: PaintBlend::Normal,
                clings: false,
                strength: 1.0,
                paint: Mask::new("own".into(), &field),
                wiped: None,
                finish,
            }],
            inside: Inside {
                layers: vec![
                    (Within::Depth(0.004), look([250, 220, 0])),
                    (Within::Depth(1.0), look([0, 0, 250])),
                ],
                cuts: None,
            },
            ..Coats::default()
        };
        let all = coated(&model, [], &[], &coats, SIDE);
        let mut skin = all.iter().filter(|t| t.kind == flesh_mesh::Kind::Skin);
        let color = skin.find(|texture| texture.shows == "color").unwrap();
        let mut counts = [0; 3];
        for pixel in color.pixels.chunks(3) {
            let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
            counts[0] += usize::from(r > b + 100 && g > b + 100);
            counts[1] += usize::from(b > r + 100 && b > g + 100);
            counts[2] += usize::from(g > r + 60 && g > b + 60);
        }
        counts
    };
    let green = look([0, 220, 0]);
    let worn = |wears| Finish {
        wears,
        places: Places {
            edges: 100,
            ..Places::default()
        },
        ..green
    };
    let [thin, deep, own] = count(worn(100));
    assert!(thin > 20 && deep > 20 && own == 0, "{thin}, {deep}, {own}");
    let [_, deeper, _] = count(worn(30));
    assert!(deeper < deep, "{deeper} and {deep}");
    let [thin, deep, own] = count(worn(0));
    assert!(thin + deep == 0 && own > 20, "{thin}, {deep}, {own}");

    let seams = |size| {
        count(Finish {
            places: Places {
                seams: 100,
                ..Places::default()
            },
            spread: Spread {
                size,
                ..Spread::default()
            },
            ..green
        })[2]
    };
    let (narrow, usual) = (seams(20), seams(50));
    assert!(narrow > 20 && usual > narrow, "{narrow} and {usual}");
    // Only around the plate, which is a small part of the creature.
    assert!(usual < SIDE * SIDE / 20, "{usual}");

    // How many nodes the window covers on the skin and on the plate.
    let nodes = |places| {
        let layer = Layer {
            blend: PaintBlend::Normal,
            clings: false,
            strength: 1.0,
            paint: Mask::new("own".into(), &field),
            wiped: None,
            finish: Finish { places, ..green },
        };
        let coats = Coats {
            painted: vec![layer],
            ..Coats::default()
        };
        let tint = Tint::new(&field, &[], &coats, 224.0, None, &AtomicBool::new(false)).unwrap();
        let mut counts = [0; 2];
        for brick in &tint.bricks {
            let covered = brick.colors.iter().filter(|color| color[3] < 128);
            counts[usize::from(brick.plate.is_some())] += covered.count();
        }
        counts
    };
    let all = nodes(Places {
        patchy: 1,
        ..Places::default()
    });
    let blotches = nodes(Places {
        patchy: 60,
        ..Places::default()
    });
    let seams = nodes(Places {
        seams: 100,
        ..Places::default()
    });
    for i in 0..2 {
        // Blotches need no other reason to be somewhere, but leave some of it out.
        assert!(
            blotches[i] > 0 && blotches[i] < all[i],
            "{blotches:?} of {all:?}"
        );
        assert!(seams[i] > 0 && seams[i] <= all[i], "{seams:?} of {all:?}");
    }
    assert!(seams[0] < all[0] / 4, "{seams:?} of {all:?}");
}

#[test]
fn claws_stay_sharp() {
    let model = model();
    let points = &model.pieces[0].versions[0].mesh.points;
    for z in [0.2, 0.02] {
        let tip = Vec3::new(0.68, 0.06, z);
        let nearest = points.iter().map(|p| p.distance(tip)).fold(1.0, f32::min);
        assert!(nearest < 0.004, "{nearest} m short");
    }
}

#[test]
fn solid_limbs_are_pieces_with_a_tip() {
    let mut armature = creature();
    let form = Form {
        sharp: 1.0,
        width: 0.6,
        hollow: 0.5,
        hook: Vec3::new(0.0, 0.0, 0.6),
        color: Vec3::new(0.2, 0.1, 0.1),
        ..Form::default()
    };
    for claw in ["front", "back"] {
        let claw = armature.find(claw).unwrap();
        armature.set_radius(claw, 0.03);
        armature.set_solid(claw, 1.0, form);
    }
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    assert_eq!(model.notices, [""; 0]);
    let names: Vec<_> = model.pieces.iter().map(|piece| &*piece.name).collect();
    assert_eq!(names, ["skin", "front", "back"]);
    let hand = model.joints.iter().position(|j| j.name == "hand_left");
    for (index, piece) in model.pieces[1..].iter().enumerate() {
        let quads = piece.versions.iter().map(|shape| shape.mesh.quads.len());
        let quads: Vec<_> = quads.collect();
        assert_eq!([quads[1] * 4, quads[2] * 16], [quads[0]; 2]);
        for shape in &piece.versions {
            for (p, weights) in shape.mesh.points.iter().zip(&shape.weights) {
                let off = field.plate_distance(index, *p).abs();
                assert!(off < 5e-4, "{off} off at {p}");
                assert_eq!(weights[..], [(hand.unwrap(), 1.0)]);
            }
            for quad in &shape.mesh.quads {
                let [a, b, c, d] = quad.map(|i| shape.mesh.points[i as usize]);
                let out = field.plate_distance(
                    index,
                    0.25 * (a + b + c + d) + 1e-3 * (c - a).cross(d - b).normalize(),
                );
                let inside = field.plate_distance(
                    index,
                    0.25 * (a + b + c + d) - 1e-3 * (c - a).cross(d - b).normalize(),
                );
                assert!(out > inside, "a quad faces in at {a}");
            }
        }
        let tip = armature.find(&piece.name).unwrap();
        let tip = armature.joint_at_rest(tip).position;
        let away = piece.versions[2]
            .mesh
            .points
            .iter()
            .map(|p| p.distance(tip));
        assert!(away.fold(f32::INFINITY, f32::min) < 3e-3);
    }
}

#[test]
fn short_fat_solid_limbs_do_not_fold() {
    let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.03, 0.03));
    // Like the ring at a knee, and like the broad head of an insect. They start inside of what
    // they grow from, so the way there doubles back.
    let knee: &[[f32; 2]] = &[[0.0, 0.023], [0.032, 0.0195]];
    let head: &[[f32; 2]] = &[
        [0.0, 0.014],
        [0.028, 0.038],
        [0.095, 0.0535],
        [0.167, 0.04],
        [0.23, 0.018],
    ];
    for (i, (name, width, stops)) in [("knee", 1.0, knee), ("head", 1.95, head)]
        .into_iter()
        .enumerate()
    {
        let joint = |[up, radius]: [f32; 2]| {
            Joint::new(
                Vec3::new(0.1 * i as f32, 0.02, 0.01) + up * Vec3::new(0.17, -0.92, -0.35),
                radius,
                0.0,
            )
        };
        let mut last = body.sprout(Armature::ROOT, None, name, joint(stops[0]));
        let form = Form {
            width,
            cover: 0.0,
            ..Form::default()
        };
        body.set_solid(last, 1.0, form);
        for (n, stop) in stops.iter().enumerate().skip(1) {
            let solid = Bone {
                solid: 1.0,
                ..Bone::default()
            };
            last = body.grow(last, format!("{name}{n}"), joint(*stop), solid);
        }
    }
    // Like a thin flap on the tail of a crocodile, hardly longer than broad, that bends back.
    let flap = [
        (Vec3::new(0.257, 0.089, 0.004), 0.0462),
        (Vec3::new(0.269, 0.122, -0.013), 0.0284),
        (Vec3::new(0.271, 0.142, -0.029), 0.0033),
    ];
    let mut last = body.sprout(
        Armature::ROOT,
        None,
        "flap",
        Joint::new(flap[0].0, flap[0].1, 0.0),
    );
    let form = Form {
        sharp: 0.5,
        width: 0.14,
        full: 0.12,
        hook: Vec3::new(0.0, 0.0, -0.12),
        cover: 0.2,
        ..Form::default()
    };
    body.set_solid(last, 1.0, form);
    for (n, (p, radius)) in flap.into_iter().enumerate().skip(1) {
        let solid = Bone {
            solid: 1.0,
            ..Bone::default()
        };
        last = body.grow(last, format!("flap{n}"), Joint::new(p, radius, 0.0), solid);
    }
    let field = body.compile().unwrap();
    let model = Model::new("insect", &body, &field).unwrap();
    for (index, piece) in model.pieces[1..].iter().enumerate() {
        for mesh in piece.versions.iter().map(|shape| &shape.mesh) {
            let (mut folded, mut whole) = (0.0, 0.0);
            for quad in &mesh.quads {
                let [a, b, c, d] = quad.map(|i| mesh.points[i as usize]);
                let normal = (c - a).cross(d - b);
                let middle = 0.25 * (a + b + c + d);
                let ahead = 1e-3 * normal.normalize_or_zero();
                let away = |p| field.plate_distance(index, p);
                whole += normal.length();
                if away(middle + ahead) < away(middle - ahead) {
                    folded += normal.length();
                }
            }
            assert!(
                folded < 0.06 * whole,
                "{} of {}",
                folded / whole,
                piece.name
            );
        }
    }
}

#[test]
fn small_pieces_only_list_the_joints_that_move_them() {
    let size = |spines: usize| {
        let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.5, 0.03));
        for i in 0..spines {
            let root = Vec3::new(0.02 * i as f32, 0.48, 0.0);
            let name = format!("spine{i}");
            let last = body.sprout(
                Armature::ROOT,
                None,
                name.clone(),
                Joint::new(root, 0.004, 0.0),
            );
            body.set_solid(last, 1.0, Form::default());
            let solid = Bone {
                solid: 1.0,
                ..Bone::default()
            };
            let tip = Joint::new(root + 0.03 * Vec3::Y, 0.002, 0.0);
            body.grow(last, format!("{name}_tip"), tip, solid);
        }
        let field = body.compile().unwrap();
        let model = Model::new("spiny", &body, &field).unwrap();
        let mut fbx = Cursor::new(Vec::new());
        write_fbx(&model, None, &mut fbx).unwrap();
        let bytes = fbx.into_inner();
        let clusters = bytes.windows(13).filter(|part| part == b"TransformLink");
        clusters.count()
    };
    // Three versions of the flesh list every joint, and each spine brings only its own.
    let (few, many) = (size(4), size(16));
    assert!(many < 5 * few, "{few} and {many}");
}

#[test]
fn tiny_solid_limbs_are_light() {
    let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.5, 0.03));
    let claws = [("claw", 0.5, 0.025), ("spine", 0.03, 0.004)];
    for (i, (name, long, radius)) in claws.into_iter().enumerate() {
        let root = Vec3::new(0.2 * i as f32, 0.48, 0.0);
        let last = body.sprout(Armature::ROOT, None, name, Joint::new(root, radius, 0.0));
        body.set_solid(last, 1.0, Form::default());
        let solid = Bone {
            solid: 1.0,
            ..Bone::default()
        };
        let tip = Joint::new(root + long * Vec3::Y, 0.5 * radius, 0.0);
        body.grow(last, format!("{name}_tip"), tip, solid);
    }
    let field = body.compile().unwrap();
    let model = Model::new("spiny", &body, &field).unwrap();
    let quads = |name: &str| {
        let piece = model.pieces.iter().find(|piece| piece.name == name);
        let versions = &piece.unwrap().versions;
        versions
            .iter()
            .map(|shape| shape.mesh.quads.len())
            .collect::<Vec<_>>()
    };
    let (claw, spine) = (quads("claw"), quads("spine"));
    assert_eq!(4 * spine[0], claw[0]);
    assert_eq!(spine.last(), claw.last());
}

#[test]
fn spines_are_joined_to_their_limb() {
    let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.5, 0.03));
    let solid = |is_secondary| Bone {
        solid: 1.0,
        is_secondary,
        ..Bone::default()
    };
    let mut root = Armature::ROOT;
    let parts = [
        ("leg", 0.05, 0.5),
        ("spine", 0.01, 0.1),
        ("barb", 0.01, 0.1),
    ];
    for (i, (name, radius, long)) in parts.into_iter().enumerate() {
        let from = Vec3::new(0.05 * i as f32, 0.48 + 0.1 * i as f32, 0.0);
        let first = body.sprout(root, None, name, Joint::new(from, radius, 0.0));
        body.set_solid(first, 1.0, Form::default());
        body.set_secondary(first, i > 0);
        let tip = Joint::new(from + long * Vec3::Y, 0.5 * radius, 0.0);
        root = body.grow(first, format!("{name}_tip"), tip, solid(i > 0));
    }
    let names = |model: &Model| -> Vec<String> {
        let pieces = model.pieces.iter();
        pieces.map(|piece| piece.name.clone()).collect()
    };
    let field = body.compile().unwrap();
    let model = Model::new("spiny", &body, &field).unwrap();
    let joined = model.joined();
    assert_eq!(names(&model), ["skin", "leg", "spine", "barb"]);
    assert_eq!(names(&joined), ["skin", "leg"]);
    assert_eq!(model.sizes(), joined.sizes());
    for shape in &joined.pieces[1].versions {
        let points = shape.mesh.points.len();
        assert_eq!([shape.normals.len(), shape.weights.len()], [points; 2]);
        assert_eq!(shape.uvs.len(), shape.mesh.quads.len());
        let last = shape.mesh.quads.iter().flatten().max();
        assert_eq!(*last.unwrap() as usize, points - 1);
    }
    // One that the artist wants in a layer of its own stays by itself.
    body.set_export_layer("spine", Some("spines"));
    let model = Model::new("spiny", &body, &field).unwrap();
    assert_eq!(names(&model.joined()), ["skin", "leg", "spine"]);
}

#[test]
fn thin_wings_keep_their_outline() {
    let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.5, 0.03));
    let place = |t: f32| Vec3::new(0.0, 0.48 + t, 0.2 * (3.0 * t).sin());
    let radius = |t: f32| 0.012 * (1.0 - t.powi(6)).max(0.01).sqrt();
    let root = Joint::new(place(0.0), radius(0.0), 0.0);
    let mut last = body.sprout(Armature::ROOT, None, "wing", root);
    let form = Form {
        width: 12.0,
        ..Form::default()
    };
    body.set_solid(last, 1.0, form);
    for i in 1..=12 {
        let t = i as f32 / 12.0;
        let solid = Bone {
            solid: 1.0,
            ..Bone::default()
        };
        let joint = Joint::new(place(t), radius(t), 0.0);
        last = body.grow(last, format!("wing_{i}"), joint, solid);
    }
    let field = body.compile().unwrap();
    let model = Model::new("winged", &body, &field).unwrap();
    let wing = model.pieces.iter().find(|piece| piece.name == "wing");
    let mesh = &wing.unwrap().versions[0].mesh;
    let off = mesh.quads.iter().map(|quad| {
        let middle: Vec3 = quad.iter().map(|i| mesh.points[*i as usize]).sum();
        field.plate_distance(0, 0.25 * middle).abs()
    });
    let mean = off.sum::<f32>() / mesh.quads.len() as f32;
    assert!(mean < 4e-4, "{mean} off on average");

    // It gets about as much texture across as along.
    let shape = &wing.unwrap().versions[0];
    let mut seen = [[0.0; 2]; 2];
    for (quad, uvs) in shape.mesh.quads.iter().zip(&shape.uvs) {
        for i in 0..4 {
            let [from, to] = [i, (i + 1) % 4].map(|i| shape.mesh.points[quad[i] as usize]);
            let way = to - from;
            let is_across = usize::from(way.y.abs() < 0.5 * way.length());
            seen[is_across][0] += way.length();
            seen[is_across][1] += uvs[i].distance(uvs[(i + 1) % 4]);
        }
    }
    let [along, across] = seen.map(|[long, shown]| shown / long);
    assert!(
        across > 0.8 * along,
        "{across} of texture across and {along} along"
    );
    // And its thin ends and edges don't take what its faces need.
    let [mut faces, mut rest] = [0.0, 0.0];
    for (quad, [a, b, c, d]) in shape.mesh.quads.iter().zip(&shape.uvs) {
        let [p, q, r, s] = quad.map(|i| shape.mesh.points[i as usize]);
        let normal = (r - p).cross(s - q).normalize_or_zero();
        let taken = 0.5 * (*c - *a).perp_dot(*d - *b).abs();
        let is_face = normal.x.abs() < 0.5 && normal.y.abs() < 0.9;
        *(if is_face { &mut faces } else { &mut rest }) += taken;
    }
    assert!(
        rest < 0.2 * faces,
        "{rest} for the edges, {faces} for the faces"
    );
}

#[test]
fn stout_solid_limbs_are_round() {
    let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.5, 0.03));
    let solid = Bone {
        solid: 1.0,
        ..Bone::default()
    };
    let root = Joint::new(Vec3::Y * 0.3, 0.12, 0.0);
    let root = body.sprout(Armature::ROOT, None, "ring", root);
    body.set_solid(root, 1.0, Form::default());
    body.grow(root, "end", Joint::new(Vec3::Y * 0.8, 0.12, 0.0), solid);
    let field = body.compile().unwrap();
    let model = Model::new("ringed", &body, &field).unwrap();
    let ring = model.pieces.iter().find(|piece| piece.name == "ring");
    let mesh = &ring.unwrap().versions[0].mesh;
    let off = mesh.quads.iter().map(|quad| {
        let middle: Vec3 = quad.iter().map(|i| mesh.points[*i as usize]).sum();
        field.plate_distance(0, 0.25 * middle).abs()
    });
    let most = off.fold(0.0, f32::max);
    assert!(most < 1.2e-3, "a flat spot of {most}");
}

/// A short way in used to turn a row of the mesh around.
#[test]
fn a_short_way_in_does_not_twist_a_solid_limb() {
    let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.5, 0.03));
    let solid = Bone {
        solid: 1.0,
        ..Bone::default()
    };
    let start = Joint::new(Vec3::Y * 0.004, 0.08, 0.0);
    let mut last = body.sprout(Armature::ROOT, None, "plate", start);
    body.set_solid(last, 1.0, Form::default());
    for i in 1..4 {
        let joint = Joint::new(Vec3::Y * 0.3 * i as f32, 0.08, 0.0);
        last = body.grow(last, format!("p{i}"), joint, solid.clone());
    }
    let field = body.compile().unwrap();
    let model = Model::new("plated", &body, &field).unwrap();
    let plate = model.pieces.iter().find(|piece| piece.name == "plate");
    let mesh = &plate.unwrap().versions[0].mesh;
    for quad in &mesh.quads {
        let [a, b, c, d] = quad.map(|i| mesh.points[i as usize]);
        let halves = [(b - a).cross(c - a), (c - a).cross(d - a)].map(Vec3::normalize_or_zero);
        assert!(halves[0].dot(halves[1]) > 0.5, "twisted at {a}");
    }
}

#[test]
fn joints_move_the_flesh_beyond_them() {
    let model = model();
    let joint = |name: &str| {
        model
            .joints
            .iter()
            .position(|joint| joint.name == name)
            .unwrap()
    };
    assert_eq!(
        model.joints[joint("hand_left")].parent,
        Some(joint("elbow_left"))
    );
    let shape = &model.pieces[0].versions[0];
    let mover = |p: Vec3| {
        let points = shape.mesh.points.iter().zip(&shape.weights);
        let nearest = points.min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)));
        let shares = nearest.unwrap().1;
        assert!((shares.iter().map(|share| share.1).sum::<f32>() - 1.0).abs() < 1e-4);
        let most = shares.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
        // Those along a limb only turn about it.
        match model.joints[most].role {
            Role::Twist => model.joints[most].parent.unwrap(),
            _ => most,
        }
    };
    assert_eq!(mover(Vec3::new(0.5, 0.32, 0.05)), joint("elbow_left"));
    assert_eq!(mover(Vec3::new(-0.5, 0.32, 0.05)), joint("elbow_right"));
    assert_eq!(mover(Vec3::new(0.0, 0.25, 0.2)), joint("hips"));
}

#[test]
fn files_hold_the_quads() {
    let model = model();
    let mut obj = Vec::new();
    write_obj(&model, 2, &mut obj).unwrap();
    let obj = String::from_utf8(obj).unwrap();
    let faces = obj.lines().filter(|line| line.starts_with("f "));
    assert_eq!(faces.count(), model.sizes()[2]);
    let mut fbx = Cursor::new(Vec::new());
    write_fbx(&model, None, &mut fbx).unwrap();
    assert!(fbx.get_ref().starts_with(b"Kaydara FBX Binary"));
}

#[test]
fn eyes_can_be_as_close_as_they_like() {
    let joint = |y, radius| Joint::new(Vec3::new(0.0, y, 0.0), radius, 0.03);
    let mut armature = Armature::new("chest", joint(0.0, 0.1));
    armature.grow(Armature::ROOT, "neck", joint(0.3, 0.06), Bone::default());
    let bald = armature.compile().unwrap();
    for i in 0..5 {
        for (side, x) in [("left", 1.0), ("right", -1.0)] {
            let seat = Vec3::new(0.022 * x, 0.2 + 0.03 * i as f32, 0.1);
            let eye = Eye::on(format!("eye{i}_{side}").as_str(), &bald, seat, 0.02);
            armature.add_eye(eye.unwrap());
        }
    }
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    assert!(model.sizes()[2] > 100);
}

#[test]
fn eyes_have_lids_that_shut() {
    let joint = |y, z, radius| Joint::new(Vec3::new(0.0, y, z), radius, 0.03);
    let mut armature = Armature::new("chest", joint(0.0, 0.0, 0.1));
    let neck = joint(0.3, 0.05, 0.06);
    let neck = armature.grow(Armature::ROOT, "neck", neck, Bone::default());
    armature.grow(neck, "nose", joint(0.3, 0.3, 0.05), Bone::default());
    let bald = armature.compile().unwrap();
    for (name, x) in [("eye_left", 1.0), ("eye_right", -1.0)] {
        let seat = Vec3::new(0.055 * x, 0.32, 0.17);
        armature.add_eye(Eye::on(name, &bald, seat, 0.02).unwrap());
    }
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    assert_eq!(model.blink.len(), 4);
    let eye = &field.eyes()[0];
    for shape in &model.pieces[0].versions {
        let mesh = &shape.mesh;
        let sides = mesh.quads.iter();
        let sides = sides.flat_map(|q| (0..4).map(|k| (q[k], q[(k + 1) % 4])));
        let sides: std::collections::HashSet<_> = sides.collect();
        assert_eq!(sides.len(), 4 * mesh.quads.len());
        assert!(sides.iter().all(|(a, b)| sides.contains(&(*b, *a))));

        // How much of the ball shows between the lids, at the middle of the eye.
        let shut = mesh.points.iter().zip(&shape.weights).map(|(p, shares)| {
            let moved = shares.iter().filter_map(|(joint, share)| {
                let (_, turn) = model.blink.iter().find(|(lid, _)| lid == joint)?;
                let pivot = model.joints[*joint].position;
                Some((pivot + *turn * (*p - pivot) - *p) * *share)
            });
            *p + moved.sum::<Vec3>()
        });
        let shut: Vec<Vec3> = shut.collect();
        let gap = |points: &[Vec3]| {
            let look = eye.turn * Vec3::Z;
            let outside = points.iter().map(|p| *p - eye.center);
            let outside = outside.filter(|way| way.length() > eye.size);
            let angles = outside.map(|way| way.angle_between(look));
            angles.fold(f32::INFINITY, f32::min)
        };
        assert!(gap(&mesh.points) > 0.35, "{}", gap(&mesh.points));
        assert!(gap(&shut) < 0.12, "{}", gap(&shut));
    }
}

#[test]
fn expressions_become_shapes() {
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
    let field = armature.compile().unwrap();
    let expression = |name: &str, openings: &[(&str, f32)]| Expression {
        name: name.into(),
        openings: openings
            .iter()
            .map(|(name, to)| ((*name).into(), *to))
            .collect(),
        ..Expression::default()
    };
    armature.set_expression(expression("jawOpen", &[("head", 0.5)]));
    armature.set_expression(expression(
        "eyeBlink",
        &[("eye_left", 0.0), ("eye_right", 0.0)],
    ));
    armature.set_expression(expression("eyeLookUp", &[("eye_left.look_up", 0.4)]));
    armature.set_expression(expression("cheekPuff", &[]));
    armature.set_expression(expression("snarl", &[("head", 0.3)]));
    // The skin next to the nose goes up.
    let cheek = field.head_at(Vec3::new(0.04, 0.3, 0.3));
    assert!(cheek.is_some());
    for (name, x) in [("wrinkle_left", 1.0), ("wrinkle_right", -1.0)] {
        let way = Vec3::new(x, 0.4, 0.0).normalize();
        let from = Vec3::new(0.0, 0.29, 0.28);
        let mut far = 0.0;
        while field.distance(from + way * far).value < 0.0 {
            far += 0.0005;
        }
        let mut tug = Tug::on(name, "snarl", &field, from + way * far).unwrap();
        tug = tug.pulled(&field, Vec3::new(0.0, 0.008, 0.0)).unwrap();
        armature.add_tug(tug);
    }
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    assert_eq!(model.notices, [""; 0]);

    // Capture sends both sides on their own. What does nothing is not there.
    let names: Vec<&str> = model.faces.iter().map(|face| face.name.as_str()).collect();
    let expected = [
        "jawOpen",
        "eyeBlinkLeft",
        "eyeBlinkRight",
        "eyeLookUpLeft",
        "snarl",
    ];
    assert_eq!(names, expected);
    let moves = |name: &str, piece: &str| {
        let piece = model.pieces.iter().position(|other| other.name == piece)?;
        let face = model.faces.iter().find(|face| face.name == name)?;
        let (_, versions) = face.moves.iter().find(|(other, _)| *other == piece)?;
        Some((&versions[0], &model.pieces[piece].versions[0]))
    };
    let skin = model.pieces[0].name.as_str();
    for (name, side) in [("eyeBlinkLeft", 1.0), ("eyeBlinkRight", -1.0)] {
        let (moves, shape) = moves(name, skin).unwrap();
        assert!(
            moves
                .iter()
                .all(|(i, ..)| shape.mesh.points[*i as usize].x * side > 0.0)
        );
    }
    let (teeth, shape) = moves("jawOpen", "head_teeth").unwrap();
    assert_eq!(teeth.len() * 2, shape.mesh.points.len());
    assert!(moves("eyeLookUpLeft", "eye_left").is_some());

    // What the shapes do to the skin is what the creature does.
    for name in ["jawOpen", "snarl"] {
        let mut pose = Pose::default();
        pose.express(name, 1.0);
        let posed = armature.compile_posed(&pose).unwrap();
        let posed = Surface::skin(&posed);
        let (moves, shape) = moves(name, skin).unwrap();
        let mut away: Vec<f32> = moves
            .iter()
            .map(|(i, by, _)| posed.distance(shape.mesh.points[*i as usize] + *by).abs())
            .collect();
        away.sort_by(f32::total_cmp);
        let [half, nearly] = [0.5, 0.95].map(|part| away[(away.len() as f32 * part) as usize]);
        // Cheeks stretch between the jaw and the skull, as on a bone.
        assert!(half < 0.0005 && nearly < 0.01, "{name}: {half} {nearly}");
    }

    let mut file = Cursor::new(Vec::new());
    write_fbx(&model, None, &mut file).unwrap();
    let file = file.into_inner();
    let holds = |name: &str| file.windows(name.len()).any(|part| part == name.as_bytes());
    assert!(holds("eyeBlinkLeft") && holds("snarl") && !holds("cheekPuff"));
}

#[test]
fn a_kneecap_turns_halfway_and_stays_stiff() {
    let joint = |y, z, radius| Joint::new(Vec3::new(0.0, y, z), radius, 0.03);
    let mut leg = Armature::new("hip", joint(0.8, 0.0, 0.08));
    let knee = leg.grow(
        Armature::ROOT,
        "knee",
        joint(0.4, 0.02, 0.055),
        Bone::default(),
    );
    leg.grow(knee, "ankle", joint(0.0, 0.0, 0.04), Bone::default());
    let flesh = leg.compile().unwrap();
    let ring = (0..24).map(|i| {
        let (sin, cos) = (i as f32 * std::f32::consts::TAU / 24.0).sin_cos();
        Surface::skin(&flesh).settle(Vec3::new(0.04 * cos, 0.4 + 0.05 * sin, 0.09))
    });
    let ring: Vec<Vec3> = ring.collect();
    leg.add_plate(Plate::drawn("kneecap", &flesh, &ring).unwrap());
    let rest = leg.compile().unwrap();
    let model = Model::new("leg", &leg, &rest).unwrap();
    let piece = model.pieces.iter().position(|p| p.name == "kneecap");
    let piece = piece.unwrap();
    let bend = model.bends.iter().find(|bend| bend.name == "knee_bend");
    let bend = bend.unwrap();
    let shape = &model.pieces[piece].versions[0];
    let share = |i: usize| -> f32 {
        let along = shape.weights[i]
            .iter()
            .filter(|(j, _)| is_beyond(&model, *j, bend.joints[0]));
        along.map(|(_, share)| share).sum()
    };
    assert!((0.35..0.65).contains(&share(0)), "{}", share(0));

    let mut pose = Pose::default();
    pose.bend(knee, bend.turn);
    let posed = leg.compile_posed(&pose).unwrap();
    let (_, versions) = bend.plates.iter().find(|(i, _)| *i == piece).unwrap();
    let mut points = shape.mesh.points.clone();
    for (i, way, _) in &versions[0] {
        points[*i as usize] += *way;
    }
    let pivot = model.joints[bend.joints[0]].position;
    for (i, p) in points.iter().enumerate() {
        let p = p.lerp(pivot + bend.turn * (*p - pivot), share(i));
        let before = rest.plate_distance(0, shape.mesh.points[i]);
        assert!((posed.plate_distance(0, p) - before).abs() < 1e-3);
    }
}

/// A round body with a fin of three rays on both sides. `meat` is how thick the skin between
/// those is, relative to them.
fn finned(meat: f32) -> Armature {
    let joint = |p, radius| Joint::new(p, radius, 0.01);
    let mut body = Armature::new("body", joint(Vec3::ZERO, 0.15));
    for (side, x) in [("left", 1.0), ("right", -1.0)] {
        for (ray, turn) in [-0.5_f32, 0.0, 0.5].into_iter().enumerate() {
            let way = Vec3::new(x * turn.cos(), turn.sin(), 0.0);
            let mut from = Armature::ROOT;
            for (i, far) in [0.05, 0.25, 0.4].into_iter().enumerate() {
                let name = format!("ray{ray}_{side}.{i}");
                from = body.grow(from, name, joint(way * far, 0.012), Bone::default());
            }
        }
        let hook = |ray: usize, i: usize, along| Root {
            home: format!("ray{ray}_{side}.{i}").into(),
            along,
            offset: Vec3::ZERO,
        };
        let webs = [0, 1].map(|first| Web {
            name: format!("skin{first}_{side}").into(),
            sides: [first, first + 1].map(|ray| vec![hook(ray, 1, 0.0), hook(ray, 2, 0.9)]),
            thickness: 0.012 * meat,
            hollow: 0.2,
        });
        webs.into_iter().for_each(|web| body.add_web(web));
    }
    body
}

#[test]
fn fins_have_straight_rows_and_palms_are_flesh() {
    for (meat, is_skin) in [(0.2, true), (0.8, false)] {
        let body = finned(meat);
        let field = body.compile().unwrap();
        let density = Density {
            edge: 0.03,
            cuts: 1,
        };
        let meshes = flesh_mesh::mesh(Surface::skin(&field), density).unwrap();
        for mesh in &meshes {
            let mut sides = HashMap::new();
            for quad in &mesh.quads {
                for k in 0..4 {
                    *sides.entry((quad[k], quad[(k + 1) % 4])).or_insert(0) += 1;
                }
            }
            for ((a, b), count) in &sides {
                assert_eq!((*count, sides.get(&(*b, *a))), (1, Some(&1)));
            }
            // Each fin is two pillows of skin next to the body, or one with it.
            let round = mesh.points.len() + mesh.quads.len() - sides.len() / 2;
            assert_eq!(round, if is_skin { 10 } else { 2 });
        }
        let points = &meshes[0].points;
        for p in points {
            let across = Vec3::new(-p.x, p.y, p.z);
            let has_twin = points.iter().any(|q| q.distance(across) < 1e-3);
            assert!(has_twin, "nothing opposite {p}");
        }
    }
}

/// Hair stands on a creature that bulges, bends and makes faces, and goes along with all of it.
#[test]
fn strips_go_with_the_skin_that_they_grow_from() {
    let joint = |y, radius| Joint::new(Vec3::new(0.0, y, 0.0), radius, 0.02);
    let mut body = Armature::new("body", joint(0.0, 0.1));
    let elbow = body.grow(Armature::ROOT, "upper", joint(0.5, 0.08), Bone::default());
    body.grow(elbow, "lower", joint(1.0, 0.06), Bone::default());
    let field = body.compile().unwrap();
    let mut model = Model::new("furry", &body, &field).unwrap();
    // Something moves all of the skin.
    let skin = model.pieces[0].versions.iter();
    let lift = skin.map(|shape| {
        let points = 0..shape.mesh.points.len() as u32;
        points.map(|i| (i, Vec3::X, Vec3::ZERO)).collect()
    });
    let lift: Vec<_> = lift.collect();
    model.faces.push(flesh_mesh::Face {
        name: "lift".into(),
        moves: vec![(0, lift)],
    });
    let strip = |y: f32, hold: Hold| {
        let at = |far: f32, high: f32| Vec3::new(0.08 + far, y + high, 0.0);
        StripMesh {
            points: vec![at(0.0, 0.0), at(0.0, 0.02), at(0.1, 0.02), at(0.1, 0.0)],
            normals: vec![Vec3::Z; 4],
            quads: vec![[0, 1, 2, 3]],
            uvs: vec![[(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)].map(Vec2::from)],
            holds: vec![hold; 4],
        }
    };
    let root = Vec3::new(0.07, 0.8, 0.0);
    let hair = Strips {
        name: "hair".into(),
        bones: Vec::new(),
        versions: vec![strip(0.8, Hold::Skin(root)); 3],
    };
    let feathers = Strips {
        name: "feathers".into(),
        bones: vec![StripBone {
            name: "leaf".into(),
            root,
            turn: Quat::IDENTITY,
        }],
        versions: vec![strip(0.8, Hold::Bone(0)); 3],
    };
    let before = model.pieces.len();
    model.add_strips(&[hair, feathers, Strips::default()]);
    assert_eq!(model.pieces.len(), before + 2);
    let [hair, feathers] = [0, 1].map(|i| &model.pieces[before + i]);
    let share = |shape: &Shape, name: &str| -> f32 {
        let own = shape.weights[2].iter();
        let own = own.filter(|(joint, _)| model.joints[*joint].name == name);
        own.map(|(_, share)| share).sum()
    };
    for shape in &hair.versions {
        assert!(share(shape, "upper") > 0.9, "{:?}", shape.weights[2]);
    }
    let leaf = model.joints.last().unwrap();
    assert_eq!(model.joints[leaf.parent.unwrap()].name, "upper");
    assert_eq!(share(&feathers.versions[0], "leaf"), 1.0);
    for piece in [before, before + 1] {
        let face = model.faces.last().unwrap();
        let (_, moves) = face.moves.iter().find(|(own, _)| *own == piece).unwrap();
        assert_eq!(moves[0][3], (3, Vec3::X, Vec3::ZERO));
    }
    if let Some(path) = std::env::var_os("FLESH_STRIPS") {
        let file = std::fs::File::create(path).unwrap();
        flesh_mesh::write_fbx(&model, Some("pictures"), file).unwrap();
    }
}

/// Many thin ribs that start at one point, like those of a wing that opens like a fan.
#[test]
fn ribs_of_a_fan_stay_apart() {
    const RIBS: usize = 11;
    let joint = |p, radius| Joint::new(p, radius, 0.002);
    let mut body = Armature::new("body", joint(Vec3::ZERO, 0.1));
    for (side, x) in [("left", 1.0), ("right", -1.0)] {
        for rib in 0..RIBS {
            let turn = 0.12 * rib as f32;
            let way = Vec3::new(x * turn.cos(), turn.sin(), 0.0);
            let place = |far: f32| Vec3::new(x * 0.05, 0.0, 0.0) + way * far;
            let name = |i: usize| format!("rib{rib}_{side}.{i}");
            let mut from = body.sprout(Armature::ROOT, None, name(0), joint(place(0.0), 0.003));
            for (i, far) in [(1, 0.4), (2, 0.8)] {
                from = body.grow(from, name(i), joint(place(far), 0.003), Bone::default());
            }
        }
        for first in 0..RIBS - 1 {
            let hook = |rib: usize, i: usize, along| Root {
                home: format!("rib{rib}_{side}.{i}").into(),
                along,
                offset: Vec3::ZERO,
            };
            body.add_web(Web {
                name: format!("skin{first}_{side}").into(),
                sides: [first, first + 1].map(|rib| vec![hook(rib, 1, 0.2), hook(rib, 2, 0.9)]),
                thickness: 0.001,
                hollow: 0.2,
            });
        }
    }
    let field = body.compile().unwrap();
    let model = Model::new("fan", &body, &field).unwrap();
    assert!(model.notices.is_empty(), "{:?}", model.notices);
    let skin = &model.pieces[0].versions;
    for shape in skin {
        let mut sides = HashMap::new();
        for quad in &shape.mesh.quads {
            for k in 0..4 {
                *sides.entry((quad[k], quad[(k + 1) % 4])).or_insert(0) += 1;
            }
        }
        for ((a, b), count) in &sides {
            assert_eq!((*count, sides.get(&(*b, *a))), (1, Some(&1)));
        }
    }
    let count = skin[0].mesh.quads.len();
    assert!(count < 100_000, "{count} quads");
    // They go with their own bone, however close the next rib is.
    let shape = &skin[0];
    let tips = shape.mesh.points.iter().zip(&shape.weights);
    for rib in 0..RIBS {
        let name = format!("rib{rib}_left.2");
        let bone = field.parts().iter().find(|part| *part.name == *name);
        let end = bone.unwrap().posed.end();
        let near = tips.clone().filter(|(p, _)| p.distance(end) < 0.0035);
        let mut found = 0;
        for (p, shares) in near {
            let own = shares.iter().filter(|(joint, _)| {
                let limb = model.joints[*joint].name.rsplit_once('.');
                limb.is_some_and(|(limb, _)| limb == format!("rib{rib}_left"))
            });
            let own: f32 = own.map(|(_, share)| share).sum();
            assert!(own > 0.99, "{name} has {own} of {p}");
            found += 1;
        }
        assert!(found > 8, "{name} is gone");
    }
}

/// A thin crest down a back, out in the open, comes out whole and rides on the bones under it.
#[test]
fn a_crest_is_skin_on_the_back() {
    let joint = |y| Joint::new(Vec3::new(0.0, y, 0.0), 0.1, 0.02);
    let mut body = Armature::new("body", joint(0.0));
    let chest = body.grow(Armature::ROOT, "chest", joint(0.4), Bone::default());
    body.grow(chest, "head", joint(0.8), Bone::default());
    let side = |far: f32| {
        let places = [("chest", 0.3), ("chest", 0.9), ("head", 0.5)];
        let places = places.map(|(home, along)| Root {
            offset: Vec3::new(0.0, 0.0, -far),
            ..Root::on(home, along)
        });
        places.into()
    };
    body.add_web(Web {
        name: "crest".into(),
        sides: [side(0.09), side(0.3)],
        thickness: 0.004,
        hollow: 0.2,
    });
    let field = body.compile().unwrap();
    let tips: Vec<_> = field
        .webs()
        .iter()
        .map(|web| web.panel.point(0.5, 1.0))
        .collect();
    assert_eq!(tips.len(), 2);
    let density = Density {
        edge: 0.03,
        cuts: 1,
    };
    let meshes = flesh_mesh::mesh(Surface::skin(&field), density).unwrap();
    let mut sides = HashMap::new();
    for quad in &meshes[0].quads {
        for k in 0..4 {
            *sides.entry((quad[k], quad[(k + 1) % 4])).or_insert(0) += 1;
        }
    }
    for ((a, b), count) in &sides {
        assert_eq!((*count, sides.get(&(*b, *a))), (1, Some(&1)));
    }
    for tip in tips {
        let near = meshes[0].points.iter().map(|p| p.distance(tip));
        let near = near.fold(f32::INFINITY, f32::min);
        assert!(near < 0.03, "{near} from the edge at {tip}");
    }
    Model::new("crest", &body, &field).unwrap();
}

/// Two arms that end in hands with short, thick fingers, side by side.
#[test]
fn a_hand_keeps_all_its_fingers() {
    let joint = |p, radius, soft| Joint::new(p, radius, soft);
    let mut arm = Armature::new("body", joint(Vec3::ZERO, 0.15, 0.08));
    let mut tips = Vec::new();
    for (side, x) in [("left", 1.0), ("right", -1.0)] {
        let at = |p: [f32; 2]| Vec3::new(x * p[0], p[1], 0.0);
        let mut wrist = Armature::ROOT;
        let forearm = [
            ([0.075, 0.0], 0.075),
            ([0.25, 0.0], 0.0638),
            ([0.45, 0.03], 0.0542),
        ];
        for (i, (p, radius)) in forearm.into_iter().enumerate() {
            let name = format!("arm_{side}.{i}");
            wrist = arm.grow(wrist, name, joint(at(p), radius, 0.045), Bone::default());
        }
        let fingers = [
            ([-0.0053, -0.0315], [0.0901, -0.0887]),
            ([-0.0026, -0.0158], [0.1213, -0.0614]),
            ([0.0, 0.0], [0.1371, -0.0229]),
            ([0.0026, 0.0158], [0.1347, 0.0187]),
            ([0.0053, 0.0315], [0.0605, 0.0895]),
        ];
        for (finger, (from, to)) in fingers.into_iter().enumerate() {
            let [from, to] = [from, to].map(|[x, y]| at([0.45 + x, 0.03 + y]));
            let mut last = wrist;
            for i in 0..4 {
                let p = from.lerp(to, i as f32 / 3.0);
                let bone = joint(p, 0.016 - 0.0016 * i as f32, 0.0112);
                let name = format!("finger{finger}_{side}.{i}");
                last = arm.grow(last, name, bone, Bone::default());
            }
            tips.push(to + (to - from).normalize() * 0.0112);
        }
        let hook = |finger: usize, i: usize, along| Root {
            home: format!("finger{finger}_{side}.{i}").into(),
            along,
            offset: Vec3::ZERO,
        };
        for first in 0..4 {
            arm.add_web(Web {
                name: format!("palm{first}_{side}").into(),
                sides: [first, first + 1]
                    .map(|finger| vec![hook(finger, 1, 0.0), hook(finger, 2, 0.26)]),
                thickness: 0.0128,
                hollow: 0.15,
            });
        }
    }
    let field = arm.compile().unwrap().with_shortcuts();
    let density = Density {
        edge: 0.055 * field.bounding_sphere().1,
        cuts: 1,
    };
    let meshes = flesh_mesh::mesh(Surface::skin(&field), density).unwrap();
    let mesh = &meshes[1];
    for tip in tips {
        let near = mesh.points.iter().map(|p| p.distance(tip));
        let near = near.fold(f32::INFINITY, f32::min);
        assert!(near < 0.004, "{near} from the finger at {tip}");
    }
    let is_folded = |quad: &&[u32; 4]| {
        let [a, b, c, d] = quad.map(|i| mesh.points[i as usize]);
        let out = field.normal_at_rest(0.25 * (a + b + c + d));
        (c - a).cross(d - b).dot(out) <= 0.0
    };
    let folded = mesh.quads.iter().filter(is_folded).count();
    // Only deep in the clefts where skin and fingers meet.
    assert!(folded * 60 < mesh.quads.len(), "{folded} folded quads");
}

#[test]
fn joints_bend_the_way_they_are_made_to() {
    let joint = |x, y| Joint::new(Vec3::new(x, y, 0.0), 0.05, 0.03);
    let mut arm = Armature::new("shoulder", joint(0.0, 0.0));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.3, 0.0), Bone::default());
    let wrist = arm.grow(elbow, "wrist", joint(0.6, 0.0), Bone::default());
    arm.grow(wrist, "tip", joint(0.8, 0.0), Bone::default());
    let way = arm.way_toward(elbow, Vec3::Y);
    let range = [-0.1, 1.2];
    arm.set_turning(
        elbow,
        Turning::Hinge {
            way,
            range,
            give: [0.0; 2],
            twist: [0.0; 2],
            follows: false,
        },
    );
    arm.set_turning(wrist, Turning::Locked);
    let model = Model::new("arm", &arm, &arm.compile().unwrap()).unwrap();
    let names: Vec<_> = model.bends.iter().map(|bend| &*bend.name).collect();
    assert_eq!(names, ["elbow_bend"]);
    let turn = model.bends[0].turn;
    assert!(
        (turn.to_scaled_axis() - 1.2 * Vec3::Z).length() < 1e-3,
        "{turn}"
    );
}

/// A chest with a shoulder blade that glides over its back, and an arm that hangs from that.
fn shouldered() -> (Armature, [JointId; 2]) {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.02);
    let wide = Bone {
        sections: [CrossSection::new(1.5, 0.0, 0.0); 2],
        ..Bone::default()
    };
    let mut body = Armature::new("hips", joint(0.0, 0.0, 0.0, 0.11));
    let waist = body.grow(
        Armature::ROOT,
        "waist",
        joint(0.0, 0.2, 0.0, 0.11),
        wide.clone(),
    );
    let chest = body.grow(waist, "chest", joint(0.0, 0.45, 0.0, 0.13), wide.clone());
    let blade = joint(0.07, 0.3, -0.09, 0.035);
    let blade = body.sprout(waist, Some((chest, 0.4)), "blade", blade);
    let mut last = blade;
    let mut shoulder = blade;
    for (name, x, y, z, radius) in [
        ("shoulder", 0.17, 0.42, -0.05, 0.045),
        ("elbow", 0.4, 0.35, -0.05, 0.035),
        ("hand", 0.6, 0.25, -0.03, 0.03),
    ] {
        last = body.grow(last, name, joint(x, y, z, radius), Bone::default());
        if name == "shoulder" {
            shoulder = last;
        }
    }
    body.set_glide(blade, 0.06);
    (body, [blade, shoulder])
}

#[test]
fn a_secondary_bone_is_only_seen_in_the_skin() {
    let (mut body, [blade, shoulder]) = shouldered();
    let rest = body.compile().unwrap();
    let whole = Model::new("body", &body, &rest).unwrap();
    body.set_secondary(blade, true);
    let model = Model::new("body", &body, &rest).unwrap();
    let find = |name: &str| model.joints.iter().position(|joint| joint.name == name);
    assert!(find("blade").is_none());
    let arm = find("shoulder").unwrap();
    // The bone that it grew from is gone, so it hangs from the one before that.
    assert_eq!(model.joints[arm].parent, find("waist"));
    assert_eq!(whole.sizes(), model.sizes());

    let shape = &model.pieces[0].versions[0];
    let bend = model
        .bends
        .iter()
        .find(|bend| bend.name == "blade_glide_on");
    let bend = bend.unwrap();
    assert_eq!(bend.joints, [arm]);
    let mut pose = Pose::default();
    pose.glide(blade, Vec2::X * 0.06);
    let place = body
        .joints(&pose)
        .into_iter()
        .find(|(id, _)| *id == shoulder);
    let from = model.joints[arm].position;
    assert!((place.unwrap().1 - from).distance(bend.shifts[0]) < 1e-5);
    let posed = body.compile_posed(&pose).unwrap();
    // Off by this much with and without the shape.
    let mut away = [0.0_f32; 2];
    let mut stretched: f32 = 0.0;
    let mut placed = Vec::new();
    let mut moved = vec![Vec3::ZERO; shape.mesh.points.len()];
    for (i, way, _) in &bend.moves[0] {
        moved[*i as usize] = *way;
    }
    for (i, p) in shape.mesh.points.iter().enumerate() {
        let along = shape.weights[i].iter();
        let along = along.filter(|(joint, _)| is_beyond(&model, *joint, arm));
        let share: f32 = along.map(|(_, share)| share).sum();
        for (which, p) in [*p, *p + moved[i]].into_iter().enumerate() {
            let there = from + bend.shifts[0] + bend.turn * (p - from);
            let there = p.lerp(there, share);
            away[which] += posed.whole_skin(there).abs();
            if which == 1 {
                placed.push(there);
            }
        }
    }
    assert!(away[1] < 0.25 * away[0], "{away:?}");
    // The skin slides over the blade and does not tear.
    for [a, b] in faces_of_edges(&shape.mesh.quads).into_keys() {
        let [a, b] = [a, b].map(|i| i as usize);
        stretched = stretched.max(placed[a].distance(placed[b]));
    }
    let edges = faces_of_edges(&shape.mesh.quads).into_keys();
    let points = &shape.mesh.points;
    let longest = edges.map(|[a, b]| points[a as usize].distance(points[b as usize]));
    let longest = longest.fold(0.0, f32::max);
    assert!(stretched < 2.0 * longest, "{stretched} from {longest}");
    let mut file = Cursor::new(Vec::new());
    write_fbx(&model, None, &mut file).unwrap();
}

/// How many faces each edge has.
fn faces_of_edges(quads: &[[u32; 4]]) -> HashMap<[u32; 2], usize> {
    let mut edges = HashMap::new();
    for quad in quads {
        for i in 0..4 {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            *edges.entry([a.min(b), a.max(b)]).or_insert(0) += 1;
        }
    }
    edges
}

#[test]
fn bones_and_flesh_come_apart_whole() {
    let joint = |x, y, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.02);
    let mut body = Armature::new("hips", joint(0.0, 0.0, 0.12));
    let chest = body.grow(
        Armature::ROOT,
        "chest",
        joint(0.0, 0.6, 0.12),
        Bone::default(),
    );
    let solid = || Bone {
        solid: 1.0,
        ..Bone::default()
    };
    let mut limb = |from, on, name: &str, a: [f32; 3], b: [f32; 3]| {
        let start = body.sprout(from, on, name, joint(a[0], a[1], a[2]));
        body.set_solid(start, 1.0, Form::default());
        let end = joint(b[0], b[1], b[2]);
        body.grow(start, format!("{name}_end"), end, solid())
    };
    let on = Some((chest, 0.5));
    limb(
        Armature::ROOT,
        on,
        "spine",
        [0.0, 0.2, 0.03],
        [0.0, 0.4, 0.03],
    );
    let arm = limb(chest, None, "arm", [0.05, 0.6, 0.04], [0.5, 0.6, 0.04]);
    limb(arm, None, "claw", [0.52, 0.6, 0.03], [0.7, 0.55, 0.01]);

    let rest = body.compile().unwrap();
    // The spine does not show, so it is not in the creature as a whole.
    let whole = Model::new("body", &body, &rest).unwrap();
    assert!(whole.pieces.iter().all(|piece| piece.name != "spine"));
    let layers = Model::layers("body", &body, None, &rest).unwrap();
    let [(_, flesh), (_, bones)] = &layers[..] else {
        panic!("there are {} layers", layers.len());
    };
    let names: Vec<&str> = bones.pieces.iter().map(|piece| &*piece.name).collect();
    assert_eq!(names, ["spine", "arm", "claw"]);
    assert_eq!(flesh.pieces.len(), 1);
    assert_eq!(bones.bends.len(), flesh.bends.len());
    for (a, b) in bones.joints.iter().zip(&flesh.joints) {
        assert_eq!((&a.name, a.position, a.turn), (&b.name, b.position, b.turn));
    }
    assert_eq!(bones.joints.len(), flesh.joints.len());

    let tight = flesh.bends.last().unwrap();
    assert_eq!(tight.name, "tight");
    let distance = |name: &str, p: Vec3| {
        let mut plates = rest.plates().iter();
        rest.plate_distance(plates.position(|plate| &*plate.name == name).unwrap(), p)
    };
    for (shape, moves) in flesh.pieces[0].versions.iter().zip(&tight.moves) {
        assert!(faces_of_edges(&shape.mesh.quads).values().all(|n| *n == 2));
        let points = &shape.mesh.points;
        assert_eq!(
            (shape.depths.len(), moves.len()),
            (points.len(), points.len())
        );
        for (i, way, _) in moves {
            let (p, depths) = (points[*i as usize], shape.depths[*i as usize]);
            assert!((way.length() - depths.y).abs() < 1e-4);
            // It lies over the arm and clings to it, but leaves the claw alone.
            if p.x > 0.2 && p.x < 0.45 {
                assert!(depths.x > 0.01, "{p} is {} deep", depths.x);
                let left = distance("arm", p + *way);
                assert!((0.0..0.01).contains(&left), "{left} at {p}");
            }
            assert!(p.x < 0.62, "{p} is on the claw");
        }
    }
    body.set_export_layer("claw", Some("weapons"));
    let layers = Model::layers("body", &body, None, &rest).unwrap();
    let layers = layers
        .iter()
        .map(|(name, model)| (&**name, model.pieces.len()));
    let layers: Vec<_> = layers.collect();
    assert_eq!(layers, [("flesh", 1), ("bones", 2), ("weapons", 1)]);
    for model in [bones, flesh] {
        write_fbx(model, None, &mut Cursor::new(Vec::new())).unwrap();
        assert!(!baked(model, [], &[], 64).is_empty());
    }
}

/// A block that a few thin spines stand on, like those on the foreleg of a mantis.
#[test]
fn thin_spines_stay_on_in_every_version() {
    let joint = |p, radius| Joint::new(p, radius, 0.01);
    let mut leg = Armature::new("leg", joint(Vec3::ZERO, 0.05));
    let end = joint(Vec3::new(0.0, 0.5, 0.0), 0.04);
    leg.grow(Armature::ROOT, "shin", end, Bone::default());
    let mut tips = Vec::new();
    for i in 0..4 {
        let y = 0.1 + 0.1 * i as f32;
        let root = joint(Vec3::new(0.0, y, 0.035), 0.008);
        let root = leg.grow(Armature::ROOT, format!("root{i}"), root, Bone::default());
        let tip = Vec3::new(0.0, y - 0.02, 0.12);
        leg.grow(
            root,
            format!("spine{i}"),
            joint(tip, 0.004),
            Bone::default(),
        );
        tips.push(tip);
    }
    let field = leg.compile().unwrap();
    let model = Model::new("leg", &leg, &field).unwrap();
    for (version, shape) in model.pieces[0].versions.iter().enumerate() {
        for tip in &tips {
            let near = shape.mesh.points.iter().map(|p| p.distance(*tip));
            let near = near.fold(f32::INFINITY, f32::min);
            assert!(near < 0.01, "{near} from {tip} in version {version}");
        }
    }
}

/// A smooth ball gets no more quads than it needs, and one with a small bump on it gets
/// small ones there.
#[test]
fn fine_shape_gets_small_quads() {
    let joint = |p, radius| Joint::new(p, radius, 0.02);
    let mut body = Armature::new("body", joint(Vec3::ZERO, 0.3));
    let end = joint(Vec3::new(0.0, 0.6, 0.0), 0.3);
    body.grow(Armature::ROOT, "chest", end, Bone::default());
    let bump = Vec3::new(0.0, 0.3, 0.31);
    let root = joint(Vec3::new(0.0, 0.3, 0.29), 0.03);
    body.grow(Armature::ROOT, "bump", root, Bone::default());
    let field = body.compile().unwrap();
    // With some of these, a corner of a large quad lies right on the top of the bump.
    for edge in [0.1, 0.104, 0.138] {
        let density = Density {
            edge: edge * field.bounding_sphere().1,
            cuts: 1,
        };
        let meshes = flesh_mesh::mesh(Surface::skin(&field), density).unwrap();
        let mesh = &meshes[1];
        let size = |quad: &[u32; 4]| {
            let [a, b, c, d] = quad.map(|i| mesh.points[i as usize]);
            (0.25 * (a + b + c + d), 0.5 * (c - a).cross(d - b).length())
        };
        let sizes: Vec<(Vec3, f32)> = mesh.quads.iter().map(size).collect();
        let mean = |is_in: &dyn Fn(f32) -> bool| {
            let some = sizes.iter().filter(|(p, _)| is_in(p.distance(bump)));
            let some: Vec<f32> = some.map(|(_, size)| *size).collect();
            some.iter().sum::<f32>() / some.len() as f32
        };
        let (near, far) = (mean(&|away| away < 0.05), mean(&|away| away > 0.25));
        assert!(
            near * 4.0 < far,
            "{near} at the bump and {far} elsewhere, with {edge}"
        );
    }
}

/// A straight arm with two scutes over the elbow and a lump far from it.
fn scuted(is_solid: bool) -> (Armature, JointId, Field, [Vec3; 3]) {
    let joint = |x: f32| Joint::new(Vec3::X * x, 0.1, 0.02);
    let mut armature = Armature::new("root", joint(-0.6));
    let elbow = armature.grow(Armature::ROOT, "elbow", joint(0.0), Bone::default());
    armature.grow(elbow, "hand", joint(0.6), Bone::default());
    let mut field = armature.compile().unwrap();
    let mut clay = Clay::new(field.clone());
    let places = [-0.05, 0.05, -0.45].map(|x| {
        let from = Vec3::new(x, 1.0, 0.0);
        field.raycast(from, -Vec3::Y).unwrap()
    });
    let mut paint = Vec::new();
    for p in places {
        let mut lump = Scar::sculpting(Brush::Clay, 0.08, 1.0);
        let mut dab = Scar::painting("solid".into(), 0.045, 1.0);
        for i in 0..4 {
            lump.extend(clay.bind(p + Vec3::Z * 0.004 * i as f32));
            dab.extend(clay.bind(p + Vec3::Z * 0.004 * i as f32));
        }
        clay.add(&[lump]);
        paint.push(vec![dab]);
    }
    let mask = Mask::over(&clay, None, &"solid".into(), &paint).unwrap();
    let stiff = Stiff::new(&mask, clay.high()).unwrap();
    assert_eq!(stiff.patches().len(), 3);
    assert!(clay.high() > 0.01, "{}", clay.high());
    field.set_stiff(is_solid.then(|| Arc::new(stiff)));
    field.set_clay(Some(Arc::new(clay)));
    (armature, elbow, field, places)
}

/// Where the points of the finest skin are when the elbow bends as far as its shape goes.
fn posed_skin(model: &Model, elbow: usize, is_back: bool) -> (Vec<Vec3>, Vec<Vec3>) {
    let name = if is_back { "elbow_back" } else { "elbow_bend" };
    let bend = model.bends.iter().find(|bend| bend.name == name).unwrap();
    let shape = &model.pieces[0].versions[0];
    let mut points = shape.mesh.points.clone();
    for (i, way, _) in &bend.moves[0] {
        points[*i as usize] += *way;
    }
    let at = model.joints[elbow].position;
    let hand = model.joints.iter().position(|joint| joint.name == "hand");
    let moved = |joint: usize| joint == elbow || Some(joint) == hand;
    let posed = points.iter().zip(&shape.weights).map(|(p, weights)| {
        let shares = weights.iter().filter(|(joint, _)| moved(*joint));
        let share: f32 = shares.map(|(_, share)| share).sum();
        p.lerp(at + bend.turn * (*p - at), share)
    });
    (shape.mesh.points.clone(), posed.collect())
}

#[test]
fn sculpted_skin_stays_sculpted_when_a_joint_bends() {
    let (armature, _, field, [.., far]) = scuted(false);
    let model = Model::new("arm", &armature, &field).unwrap();
    let elbow = model.joints.iter().position(|joint| joint.name == "elbow");
    let (rest, posed) = posed_skin(&model, elbow.unwrap(), false);
    let mut count = 0;
    for (p, there) in rest.iter().zip(&posed) {
        if p.distance(far) < 0.08 {
            count += 1;
            assert!(p.distance(*there) < 2e-3, "{p} went to {there}");
        }
    }
    assert!(count > 20, "{count}");
}

#[test]
fn solid_clay_keeps_its_shape_when_a_joint_bends() {
    let worst = [false, true].map(|is_solid| {
        let (armature, _, field, places) = scuted(is_solid);
        let model = Model::new("arm", &armature, &field).unwrap();
        let elbow = model.joints.iter().position(|joint| joint.name == "elbow");
        let mut worst: f32 = 0.0;
        for is_back in [false, true] {
            let (rest, posed) = posed_skin(&model, elbow.unwrap(), is_back);
            for place in &places[..2] {
                let near = (0..rest.len()).filter(|i| rest[*i].distance(*place) < 0.03);
                let near: Vec<usize> = near.collect();
                assert!(near.len() > 8, "{}", near.len());
                for (n, i) in near.iter().enumerate() {
                    for j in &near[..n] {
                        let [then, now] = [&rest, &posed].map(|all| all[*i].distance(all[*j]));
                        worst = worst.max((now - then).abs());
                    }
                }
            }
        }
        worst
    });
    let [soft, solid] = worst;
    assert!(soft > 0.005 && solid < 0.0015, "soft {soft}, solid {solid}");
}

fn baked<'a>(
    model: &Model,
    scars: impl IntoIterator<Item = &'a Scar>,
    masks: &[Mask],
    side: usize,
) -> Vec<Texture> {
    coated(model, scars, masks, &Coats::default(), side)
}

fn coated<'a>(
    model: &Model,
    scars: impl IntoIterator<Item = &'a Scar>,
    masks: &[Mask],
    coats: &Coats,
    side: usize,
) -> Vec<Texture> {
    let mut all = Vec::new();
    let done = |texture| {
        all.push(texture);
        Ok::<_, ()>(())
    };
    bake(model, scars, masks, coats, side, done).unwrap();
    all
}

/// Quads used to bridge the open air between two fingers, far out from where they meet.
#[test]
fn nothing_spans_the_air_between_fingers() {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.004);
    let mut hand = Armature::new("wrist", joint(0.0, 0.0, 0.0, 0.03));
    let palm = joint(0.08, 0.0, 0.0, 0.032);
    let palm = hand.grow(Armature::ROOT, "palm".to_owned(), palm, Bone::default());
    for (name, y, far) in [("one", 0.019, 0.03), ("two", -0.019, -0.03)] {
        let root = joint(0.11, y, 0.0, 0.0195);
        let root = hand.grow(palm, format!("{name}_root"), root, Bone::default());
        let tip = joint(0.22, far, 0.0, 0.013);
        hand.grow(root, format!("{name}_tip"), tip, Bone::default());
    }
    let field = hand.compile().unwrap();
    let model = Model::new("hand", &hand, &field).unwrap();
    let mesh = &model.pieces[0].versions[0].mesh;
    let mut worst: f32 = 0.0;
    for quad in &mesh.quads {
        let center = quad.iter().map(|i| mesh.points[*i as usize]).sum::<Vec3>() / 4.0;
        worst = worst.max(field.distance(center).value);
    }
    assert!(worst < 0.001, "a quad is {worst} away from the skin");
}

#[test]
fn a_paint_layer_can_tint_what_is_below_instead_of_covering_it() {
    const SIDE: usize = 512;
    let armature = creature();
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    // The average color where the look goes by itself.
    let average = |blend: PaintBlend, strength: f32| {
        let coats = Coats {
            painted: vec![Layer {
                blend,
                clings: false,
                strength,
                paint: Mask::new("own".into(), &field),
                wiped: None,
                finish: Finish {
                    color: [120, 120, 120],
                    places: Places {
                        top: 100,
                        ..Places::default()
                    },
                    ..Finish::SCAR
                },
            }],
            ..Coats::default()
        };
        let all = coated(&model, [], &[], &coats, SIDE);
        let color = all.iter().find(|texture| texture.shows == "color").unwrap();
        let mut sums = [0; 3];
        for pixel in color.pixels.chunks(3) {
            for (sum, value) in sums.iter_mut().zip(pixel) {
                *sum += u64::from(*value);
            }
        }
        sums
    };
    let bare = average(PaintBlend::Normal, 0.0);
    let glazed = average(PaintBlend::Multiply, 1.0);
    let hazy = average(PaintBlend::Screen, 1.0);
    for i in 0..3 {
        assert!(glazed[i] < bare[i], "{glazed:?} {bare:?}");
        assert!(hazy[i] > bare[i], "{hazy:?} {bare:?}");
    }
    // The red of the skin still shows, which it does not through a coat of gray.
    let red = |[r, g, _]: [u64; 3]| r as f32 / g as f32;
    assert!(red(glazed) > red(average(PaintBlend::Normal, 1.0)));
}

#[test]
fn a_look_can_change_one_thing_and_leave_the_others() {
    const SIDE: usize = 512;
    let armature = creature();
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let with = |finish: Finish| {
        let coats = Coats {
            painted: vec![Layer {
                blend: PaintBlend::Normal,
                clings: false,
                strength: 1.0,
                paint: Mask::new("own".into(), &field),
                wiped: None,
                finish: Finish {
                    keeps_color: true,
                    keeps_shine: true,
                    places: Places {
                        top: 100,
                        ..Places::default()
                    },
                    ..finish
                },
            }],
            ..Coats::default()
        };
        coated(&model, [], &[], &coats, SIDE)
    };
    let finish = Finish::SCAR;
    let bare = with(finish);
    let pixels = |all: &[Texture], shows: &str| {
        let found = all.iter().find(|texture| texture.shows == shows);
        found.map(|texture| texture.pixels.clone())
    };
    // Which textures of the skin are not as they were.
    let changed = |finish: Finish| -> Vec<String> {
        let all = with(finish);
        let own = all
            .iter()
            .filter(|now| pixels(&bare, &now.shows).as_ref() != Some(&now.pixels));
        own.map(|texture| texture.shows.clone()).collect()
    };
    assert!(changed(finish).is_empty());
    assert_eq!(
        changed(Finish {
            light: 80,
            ..finish
        }),
        ["subsurface", "translucency"]
    );
    let raised = Finish {
        raised: 60,
        ..finish
    };
    assert_eq!(changed(raised), ["normal", "height"]);
    let height = |raised| pixels(&with(Finish { raised, ..finish }), "height").unwrap();
    // It is all the way up where the look is, or all the way down.
    let (up, down) = (height(60), height(-60));
    let most = up
        .iter()
        .zip(&down)
        .filter(|(up, down)| **up > 250 && **down < 5);
    assert!(most.count() > SIDE);
    // And light falls on its edges, not only on a few pixels that were rounded another way.
    let [flat, bent] = [&bare, &with(raised)].map(|all| pixels(all, "normal").unwrap());
    let bent = flat.iter().zip(&bent).filter(|(a, b)| a.abs_diff(**b) > 3);
    let bent = bent.count();
    assert!(bent > SIDE, "{bent}");
    let sum = |light, shows| -> u64 {
        let all = pixels(&with(Finish { light, ..finish }), shows).unwrap();
        all.iter().map(|v| u64::from(*v)).sum()
    };
    assert!(sum(80, "subsurface") > sum(0, "subsurface"));
    assert!(sum(-80, "translucency") < sum(0, "translucency"));
}

#[test]
fn a_paint_layer_can_follow_the_one_below_it() {
    const SIDE: usize = 512;
    let armature = creature();
    let field = armature.compile().unwrap();
    let model = Model::new("creature", &armature, &field).unwrap();
    let layer = |color, places, strength, clings| Layer {
        blend: PaintBlend::Normal,
        clings,
        strength,
        paint: Mask::new("own".into(), &field),
        wiped: None,
        finish: Finish {
            color,
            places,
            // So that the edge is narrow.
            spread: flesh_kernel::Spread {
                contrast: 90,
                ..Default::default()
            },
            ..Finish::SCAR
        },
    };
    let nowhere = Places::default();
    let top = Places {
        top: 100,
        ..nowhere
    };
    let on = Places {
        below: 100,
        ..nowhere
    };
    let rim = Places {
        around: 100,
        ..nowhere
    };
    // How many pixels are green, which is the upper one, and how many are blue.
    let count = |lower: f32, upper: Places, clings: bool| {
        let coats = Coats {
            painted: vec![
                layer([0, 0, 250], top, lower, false),
                layer([0, 220, 0], upper, 1.0, clings),
            ],
            ..Coats::default()
        };
        let all = coated(&model, [], &[], &coats, SIDE);
        let color = all.iter().find(|texture| texture.shows == "color").unwrap();
        let pixels = color.pixels.chunks(3);
        let mut counts = [0; 2];
        for pixel in pixels {
            let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
            counts[0] += usize::from(g > r + 60 && g > b + 60);
            counts[1] += usize::from(b > r + 60 && b > g + 60);
        }
        counts
    };
    let [none, all] = count(1.0, nowhere, false);
    assert!(none == 0 && all > 1000, "{none} {all}");
    // It covers the one below, and only that.
    let [covered, left] = count(1.0, on, false);
    assert!(
        covered > all / 2 && left < all / 10,
        "{covered} {left} of {all}"
    );
    // That works just as well if the one below does not show itself.
    let [hidden, blue] = count(0.0, on, false);
    assert!(
        hidden > covered / 2 && blue == 0,
        "{hidden} {blue} of {covered}"
    );
    // A rim leaves the middle.
    let [rim, middle] = count(1.0, rim, false);
    assert!(rim > 0 && middle > 0, "{rim} {middle}");
    assert!(rim < covered, "{rim} {covered}");
    // What clings is only where the other one is.
    let shape = Places {
        folds: 100,
        edges: 100,
        ..nowhere
    };
    let [free, _] = count(1.0, shape, false);
    let [clinging, _] = count(1.0, shape, true);
    assert!(clinging < free, "{clinging} {free}");
}

#[test]
fn skin_does_not_zigzag_where_limbs_touch() {
    // Two fingers that lie against each other at an angle, so that the crease between them
    // runs across the quads.
    let joint = |x, y, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.001);
    let mut hand = Armature::new("wrist", joint(0.0, -0.3, 0.1));
    let palm = hand.grow(
        Armature::ROOT,
        "palm",
        joint(0.0, 0.0, 0.1),
        Bone::default(),
    );
    for (side, x) in [("left", 1.0), ("right", -1.0)] {
        let knuckle = joint(0.03 + 0.05 * x, 0.1 + 0.02 * x, 0.052);
        let knuckle = hand.grow(palm, format!("knuckle_{side}"), knuckle, Bone::default());
        let tip = joint(0.16 + 0.12 * x, 0.42 - 0.05 * x, 0.04);
        hand.grow(knuckle, format!("tip_{side}"), tip, Bone::default());
    }
    let field = hand.compile().unwrap();
    let model = Model::new("hand", &hand, &field).unwrap();
    let shape = &model.pieces[0].versions[0];
    let quads = &shape.mesh.quads;
    let sides = quads
        .iter()
        .flat_map(|q| (0..4).map(|k| (q[k], q[(k + 1) % 4])));
    let jumps = sides.filter(|(a, b)| {
        let [a, b] = [a, b].map(|i| shape.normals[*i as usize]);
        a.dot(b) < 0.6
    });
    let jumps = jumps.count();
    assert!(jumps * 1000 < quads.len(), "{jumps} of {}", quads.len());
}

#[test]
fn skin_that_lies_against_skin_leaves_no_line_in_the_textures() {
    const SIDE: usize = 512;
    // Two fingers side by side. The quads go straight over the narrow cleft between them.
    let joint = |x, y, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.001);
    let mut hand = Armature::new("palm", joint(0.0, 0.0, 0.1));
    for (side, x) in [("left", 0.046), ("right", -0.046)] {
        let knuckle = joint(x, 0.1, 0.052);
        let knuckle = hand.grow(Armature::ROOT, side, knuckle, Bone::default());
        let tip = joint(1.02 * x, 0.42, 0.045);
        hand.grow(knuckle, format!("tip_{side}"), tip, Bone::default());
    }
    let field = hand.compile().unwrap();
    let model = Model::new("hand", &hand, &field).unwrap();
    let steep = |scars: &[Scar]| {
        let all = baked(&model, scars, &[], SIDE);
        let normals = all
            .iter()
            .find(|texture| texture.shows == "normal")
            .unwrap();
        let steep = normals.pixels.chunks(3).filter(|normal| normal[2] < 225);
        steep.count()
    };
    let bare = steep(&[]);
    assert!(bare < 100, "{bare}");
    // What is cut into it still shows.
    let mut scar = Scar::new(0.012);
    for i in 0..24 {
        let p = Vec3::new(0.06, 0.15 + 0.008 * i as f32, 0.1);
        scar.push(&field, Surface::skin(&field).settle(p));
    }
    let cut = steep(&[scar]);
    assert!(cut > bare + 20, "{bare} to {cut}");
}
