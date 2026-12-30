//! Muscles that go around a body stay on it, however it bends and twists.

use std::{
    f32::consts::{PI, TAU},
    sync::atomic::{AtomicUsize, Ordering},
};

use flesh_creature::Document;
use flesh_kernel::{Armature, Pose, Quat, Vec3};

/// A trunk as broad as it is thick, or broader, with one muscle that goes around it.
fn trunk(from: [f32; 3], to: [f32; 3], around: f32) -> Armature {
    let end = |[along, x, z]: [f32; 3]| (along, format!("({x}, 0, {z})"));
    let ((a, a_offset), (b, b_offset)) = (end(from), end(to));
    let text = format!(
        "creature trunk {{
  anatomy {{
    bone body {{
      points = [(0, 0.9, 0), (0, 1.05, 0.01), (0, 1.2, 0.02), (0, 1.35, 0.01), (0, 1.5, 0)]
      radius = [0.13, 0.12, 0.14, 0.15, 0.08]
      aspect = 1.4
      softness = 0.03
    }}
    muscle band {{
      from = body.points[{a}]
      from_offset = {a_offset}
      to = body.points[{b}]
      to_offset = {b_offset}
      around = {around}
      thickness = 0.008
      shape = [(0.5, 0.016)]
      flat = 0.6
      soft = 0.4
    }}
  }}
}}
"
    );
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("wrap-{}-{number}.flesh", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let body = Document::open(&path).unwrap().build();
    std::fs::remove_file(path).unwrap();
    body.armature.unwrap()
}

/// How often the muscle goes around the resting trunk.
fn turns(body: &Armature) -> f32 {
    let flesh = body.compile().unwrap();
    let angle = |p: Vec3| p.x.atan2(p.z);
    let steps = flesh.strap("band").map(|part| {
        let step = angle(part.rest.end()) - angle(part.rest.start());
        (step + PI).rem_euclid(TAU) - PI
    });
    steps.sum::<f32>() / TAU
}

/// How far the muscle is off the trunk at most, and how far out of it at least.
fn air(body: &Armature, pose: &Pose) -> [f32; 2] {
    let mut bare = body.clone();
    bare.remove_strap("band");
    let [with, bare] = [body, &bare].map(|body| body.compile_posed(pose).unwrap());
    let mut most = [f32::MIN, f32::MAX];
    for part in with.strap("band") {
        let piece = &part.posed;
        for i in 0..=8 {
            let p = piece.start().lerp(piece.end(), i as f32 / 8.0);
            let [height, thick] = [bare.distance(p).value, -piece.distance(p).value];
            most = [most[0].max(height - thick), most[1].min(height + thick)];
        }
    }
    most
}

const FRONT: [f32; 2] = [0.0, 0.12];

fn cases() -> Vec<(Armature, f32)> {
    let [x, z] = FRONT;
    vec![
        // A belt, whose ends all but meet.
        (trunk([1.5, x, z], [1.52, 0.02, z], 1.0), 1.0),
        // From the belly to the back, on either side.
        (trunk([0.4, 0.02, z], [2.4, 0.02, -z], 0.5), 0.5),
        (trunk([0.4, -0.02, z], [2.4, -0.02, -z], -0.5), -0.5),
        // Its ends say how far exactly.
        (trunk([0.3, x, z], [3.2, x, -z], 1.7), 1.5),
        (trunk([0.3, x, z], [3.2, x, -z], -2.4), -2.5),
    ]
}

#[test]
fn a_muscle_goes_around_as_often_as_it_says() {
    for (body, around) in cases() {
        let turns = turns(&body);
        assert!((turns - around).abs() < 0.08, "{turns} instead of {around}");
    }
}

#[test]
fn it_stays_on_the_body_however_that_bends() {
    let ways = [
        Vec3::ZERO,
        Vec3::X * 0.4,
        Vec3::X * -0.4,
        Vec3::Z * 0.4,
        Vec3::Y * 0.5,
        Vec3::new(0.3, -0.4, 0.3),
    ];
    for (i, (body, around)) in cases().iter().enumerate() {
        for way in ways {
            let mut pose = Pose::default();
            for (joint, _) in body.joints(&Pose::default()) {
                if body.parent_of(joint).is_some() && !body.is_tip(joint) {
                    pose.bend(joint, Quat::from_scaled_axis(way));
                }
            }
            let [off, _] = air(body, &pose);
            assert!(
                off < 0.002,
                "case {i}, {around} around, bent by {way}: {off} m off"
            );
        }
    }
}

#[test]
fn it_never_cuts_through_the_body() {
    for (i, (body, _)) in cases().iter().enumerate() {
        let flesh = body.compile().unwrap();
        // Its ends are sunk in.
        let pieces: Vec<_> = flesh.strap("band").collect();
        let mut bare = body.clone();
        bare.remove_strap("band");
        let bare = bare.compile().unwrap();
        for part in &pieces[1..pieces.len() - 1] {
            let depth = -bare.distance(part.posed.start()).value;
            assert!(depth < 0.004, "case {i}: {depth} m deep");
        }
    }
}

#[test]
fn it_is_the_other_way_around_in_the_mirror() {
    let body = trunk([0.4, 0.02, 0.12], [2.4, 0.02, -0.12], 0.5);
    let strap = &body.straps()[0];
    let twin = strap.twin(&body).unwrap();
    assert_eq!(twin.around, -0.5);
    assert_eq!(twin.twin(&body).unwrap().around, 0.5);
}

#[test]
fn an_end_that_is_pulled_around_takes_it_along() {
    let body = trunk([0.6, 0.0, 0.12], [1.6, 0.0, 0.12], 0.0);
    let flesh = body.compile().unwrap();
    let mut strap = body.straps()[0].clone();
    let steps = 36;
    for (way, start) in [(1.0, 0), (-1.0, steps)] {
        for i in 0..=steps {
            let turn = (start as f32 + way * i as f32) / steps as f32 * 1.5 * TAU;
            let to = Vec3::new(0.12 * turn.sin(), 1.14, 0.015 + 0.1 * turn.cos());
            let old = strap.clone();
            assert!(strap.move_end(1, &flesh, flesh.settle_at_rest(to)));
            body.rewind(&mut strap, Some(&old), &flesh);
            // As good as none is none.
            let is_near = |around: f32| (strap.around - around).abs() < 0.12;
            assert!(is_near(turn / TAU), "{} at {turn}", strap.around);
        }
    }
    assert_eq!(strap.around, 0.0);
}

#[test]
fn how_often_it_goes_around_is_saved() {
    let body = trunk([0.4, 0.02, 0.12], [2.4, 0.02, -0.12], 0.5);
    let path = std::env::temp_dir().join(format!("wrap-saved-{}.flesh", std::process::id()));
    let text = "creature trunk {
  anatomy {
    bone body {
      points = [(0, 0.9, 0), (0, 1.2, 0), (0, 1.5, 0)]
      radius = [0.13, 0.13, 0.13]
    }
  }
}
";
    std::fs::write(&path, text).unwrap();
    let mut document = Document::open(&path).unwrap();
    let mut strap = body.straps()[0].clone();
    for end in &mut strap.ends {
        end.home = document
            .build()
            .armature
            .unwrap()
            .compile()
            .unwrap()
            .parts()[0]
            .name
            .clone();
    }
    let name = document
        .add_strap(&strap, flesh_creature::Called::Alone)
        .unwrap();
    assert!(document.text().contains("around"), "{}", document.text());
    let mut saved = document.build().armature.unwrap().straps()[0].clone();
    assert_eq!((&*saved.name, saved.around), (&*name, 0.5));
    document.release();
    saved.around = 0.0;
    assert!(document.set_strap(&saved));
    assert_eq!(document.build().armature.unwrap().straps()[0].around, 0.0);
    std::fs::remove_file(path).unwrap();
}
