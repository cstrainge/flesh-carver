//! Bends the sample creatures every way that they go, and looks for what comes loose.

use std::path::Path;

use flesh_creature::Document;
use flesh_kernel::{Armature, Field, Pose, Quat, Vec3};

/// More air than this under a muscle shows as a strand that hangs off the body, in meters.
const LOOSE: f32 = 0.018;
const POSES: u64 = 24;

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn throw(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn turn(&mut self, most: f32) -> Vec3 {
        let mut side = || (2.0 * self.throw() - 1.0) * most;
        Vec3::new(side(), side(), side())
    }
}

/// Turns every joint as far as it goes at most. In every other pose they turn much the same
/// way, so that long limbs curl up.
fn thrown(armature: &Armature, seed: u64) -> Pose {
    let mut dice = Dice(seed * 7919 + 12345);
    for _ in 0..9 {
        dice.throw();
    }
    let curl = dice.turn(1.2);
    let mut pose = Pose::default();
    for (joint, _) in armature.joints(&Pose::default()) {
        let is_fixed = armature.parent_of(joint).is_none()
            || armature.is_tip(joint)
            || armature.is_solid(joint)
            || armature.is_belly(joint);
        if is_fixed {
            continue;
        }
        let own = dice.turn(1.6);
        let turn = match seed.is_multiple_of(2) {
            true => curl + 0.2 * own,
            false => own,
        };
        pose.bend(joint, Quat::from_scaled_axis(turn));
    }
    pose
}

/// How far a strung muscle is off the body at most. `bare` is the body without them.
fn air_under(muscle: &str, posed: &Field, bare: &Field) -> f32 {
    let under = posed.strap(muscle).flat_map(|part| {
        let piece = &part.posed;
        (0..=8).map(|i| {
            let p = piece.start().lerp(piece.end(), i as f32 / 8.0);
            bare.distance(p).value + piece.distance(p).value.min(0.0)
        })
    });
    under.fold(f32::MIN, f32::max)
}

#[test]
fn muscles_stay_in_the_body_however_it_bends() {
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models");
    let mut loose = Vec::new();
    let mut count = 0;
    for file in std::fs::read_dir(models).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|end| end != "flesh") {
            continue;
        }
        let body = Document::open(&path).unwrap().build();
        let armature = body.armature.unwrap();
        let mut bare = armature.clone();
        for strap in armature.straps() {
            bare.remove_strap(&strap.name);
        }
        let held = armature.straps().iter().filter(|strap| strap.free == 0.0);
        let held: Vec<_> = held.collect();
        if held.is_empty() {
            continue;
        }
        count += held.len();
        for seed in 1..=POSES {
            let pose = thrown(&armature, seed);
            let [posed, bare] = [&armature, &bare].map(|body| body.compile_posed(&pose).unwrap());
            for strap in &held {
                let air = air_under(&strap.name, &posed, &bare);
                if air > LOOSE {
                    let file = path.file_name().unwrap().display();
                    loose.push(format!("{file} pose {seed}: {} by {air:.3} m", strap.name));
                }
            }
        }
    }
    assert!(count > 50, "only {count} muscles were looked at");
    assert!(loose.is_empty(), "{}", loose.join("\n"));
}
