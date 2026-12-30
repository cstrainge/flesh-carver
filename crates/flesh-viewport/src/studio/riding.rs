//! Whatever sits on a part turns with it as one hard piece.

use super::Studio;
use flesh_creature::Document;
use flesh_kernel::{Field, PosedHead, Quat, Vec3};
use std::path::Path;

fn open(model: &str) -> Studio {
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models");
    let document = Document::open(&models.join(model)).unwrap();
    let mut studio = Studio::open(document).unwrap();
    studio.finish_clay();
    studio
}

/// Skin of a head and which way out it is, relative to its place and its length. What is near
/// the neck bends with that.
fn skin(flesh: &Field, head: &PosedHead) -> Vec<[Vec3; 2]> {
    const AROUND: usize = 24;
    let place = &head.posed;
    let spots = (4..=19).flat_map(|i| (0..AROUND).map(move |k| (i as f32 / 20.0, k)));
    let spots = spots.filter_map(|(along, k)| {
        let (sin, cos) = (std::f32::consts::TAU * k as f32 / AROUND as f32).sin_cos();
        let out = Vec3::new(sin, cos, 0.0);
        let from = place.outside(Vec3::Z * along + out);
        let hit = flesh.raycast(from, place.turn * -out)?;
        Some([place.inside(hit), out])
    });
    spots.collect()
}

/// How far each of these is from the skin now, relative to the length of the head.
fn slips(flesh: &Field, head: &PosedHead, skin: &[[Vec3; 2]]) -> Vec<(f32, Vec3)> {
    let place = &head.posed;
    let slips = skin.iter().map(|&[at, _]| {
        let away = flesh.distance(place.outside(at)).value.abs();
        (away / place.length, at)
    });
    let mut slips: Vec<_> = slips.collect();
    slips.sort_by(|a, b| b.0.total_cmp(&a.0));
    slips
}

/// The furthest that sculpted skin may slide on a head, relative to its length.
const MOST: f32 = 0.004;

/// Chloë turned the head of the crocodile, and its eyes and nostrils went elsewhere.
#[test]
fn sculpted_skin_hide_and_eyes_turn_with_the_head() {
    let mut studio = open("crocodile.flesh");
    let head = studio.flesh().heads()[0].clone();
    // The back of the skull bends with the neck, whose skin is one with its own.
    let mut before = skin(studio.flesh(), &head);
    before.retain(|[at, _]| at.z > 0.46);
    assert!(before.len() > 220, "{}", before.len());
    let worn = |flesh: &Field, head: &PosedHead| -> Vec<_> {
        let spots = before.iter().map(|[at, _]| head.posed.outside(*at));
        spots.map(|p| flesh.worn(p).map(|w| w.color)).collect()
    };
    let eyes = |flesh: &Field, head: &PosedHead| -> Vec<_> {
        let eyes = flesh.eyes().iter();
        eyes.map(|eye| head.posed.inside(eye.center)).collect()
    };
    let hide = worn(studio.flesh(), &head);
    let sockets = eyes(studio.flesh(), &head);
    assert_eq!(sockets.len(), 4, "eyes and nostrils");

    let mut joint = studio.armature.find(&head.home).unwrap();
    let mut below = Vec::new();
    while let Some(before) = studio.armature.parent_of(joint) {
        below.push(before);
        joint = before;
    }
    assert!(below.len() > 8, "{}", below.len());
    // Far joints in the body are alike, so not all of them are tried in every way.
    let turns = [
        (Vec3::Y, 0.7),
        (-Vec3::X, 0.7),
        (Vec3::Z, 0.7),
        (Vec3::Z, 3.0),
    ];
    for (i, joint) in below.into_iter().enumerate() {
        let name = studio.armature.name(joint).to_string();
        studio.pose.set_broken(joint, true);
        for (k, (axis, angle)) in turns.into_iter().enumerate() {
            if i > 4 && (i + k) % 4 != 0 {
                continue;
            }
            let turn = Quat::from_axis_angle(head.posed.turn * axis, angle);
            studio.turn_joint(&name, turn).unwrap();
            let flesh = studio.flesh();
            let now = &flesh.heads()[0];
            let went = head.posed.turn.angle_between(now.posed.turn);
            assert!(went > 0.5, "{name} did not turn the head");
            let slips = slips(flesh, now, &before);
            assert!(slips[0].0 < MOST, "{name} {axis} {angle}: {:?}", slips[0]);
            for (a, b) in sockets.iter().zip(eyes(flesh, now)) {
                assert!(a.distance(b) < 1e-3, "{name} {axis}: {a} went to {b}");
            }
            let hides = hide.iter().zip(worn(flesh, now));
            let off = hides.filter(|(a, b)| match (a, b) {
                (Some(a), Some(b)) => a.distance(*b) > 0.02,
                (a, b) => a.is_some() != b.is_some(),
            });
            let off = off.count();
            assert!(
                off * 50 < hide.len(),
                "{name} {axis}: hide off in {off} places"
            );
            studio.turn_joint(&name, Quat::IDENTITY).unwrap();
        }
    }
}

#[test]
fn nothing_above_the_mouth_moves_when_a_jaw_opens() {
    let mut studio = open("crocodile.flesh");
    let head = studio.flesh().heads()[0].clone();
    let before = skin(studio.flesh(), &head);
    let lip = head.lower_lip();
    let lip = lip.iter().map(|p| head.posed.inside(*p).y);
    let highest = lip.fold(f32::MIN, f32::max);
    // Its long lower teeth stand outside the upper lip.
    let upper: Vec<_> = before
        .into_iter()
        .filter(|[at, _]| at.y > highest + 0.04)
        .collect();
    assert!(upper.len() > 100, "{}", upper.len());
    let widest = studio.face_dials()[0].range[1];
    for open in [0.3, 0.6, widest] {
        studio.set_face_dial(0, open);
        let flesh = studio.flesh();
        let slips = slips(flesh, &flesh.heads()[0], &upper);
        assert!(slips[0].0 < MOST, "open {open}: {:?}", slips[0]);
    }
}
