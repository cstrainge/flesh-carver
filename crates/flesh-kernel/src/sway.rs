use std::{collections::HashMap, sync::Arc};

use glam::Vec3;

use crate::{Armature, Field, Shift};

/// Plates that are less loose than this are fixed.
const STIFF: f32 = 0.01;
/// How fast the stiffest and the loosest plate swing, in radians per second.
const PACE: [f32; 2] = [42.0, 6.0];
/// How much of the swinging dies out per swing for those. 1 does not swing at all.
const DAMPING: [f32; 2] = [1.0, 0.2];
/// How far a plate can swing along the skin, relative to its size.
const FARTHEST: f32 = 0.8;
/// How far one can swing out of the skin or into it, in thicknesses. Under the skin it
/// stays there.
const OUTWARD: f32 = 2.0;
const OUTWARD_BURIED: f32 = 0.3;
/// How far it turns as it swings sideways by its own size, in radians.
const TURN: f32 = 0.5;
/// What has less than this left to go, in meters and meters per second, is still.
const STILL: [f32; 2] = [2e-4, 2e-3];

/// How loose plates swing after the body, from frame to frame.
#[derive(Clone, Debug, Default)]
pub struct Sway {
    springs: HashMap<Arc<str>, Spring>,
}

#[derive(Clone, Copy, Debug)]
struct Spring {
    /// Where the plate belongs.
    home: Vec3,
    /// How far it is from there, and how fast it goes.
    away: Vec3,
    speed: Vec3,
    /// How much of that shows in the flesh, which only gives in so far.
    shift: Shift,
}

impl Sway {
    /// Lets the loose plates swing for so many seconds. `flesh` is the body as it is
    /// now, with this sway in it. Returns whether any plate is still moving.
    pub fn advance(&mut self, armature: &Armature, flesh: &Field, seconds: f32) -> bool {
        let old = std::mem::take(&mut self.springs);
        let mut is_moving = false;
        let loose = armature.plates().iter().filter(|plate| plate.loose > STIFF);
        for (plate, posed) in loose.filter_map(|p| Some((p, flesh.plate(&p.name)?))) {
            let home = posed.home.middle;
            let mut spring = match old.get(&plate.name) {
                // It stays behind when its home moves.
                Some(old) => Spring {
                    home,
                    away: old.away + old.home - home,
                    ..*old
                },
                None => Spring {
                    home,
                    away: Vec3::ZERO,
                    speed: Vec3::ZERO,
                    shift: Shift::default(),
                },
            };
            spring.swing(plate.loose, seconds);
            let [near, slow] = STILL;
            if spring.away.length() < near && spring.speed.length() < slow {
                spring.away = Vec3::ZERO;
                spring.speed = Vec3::ZERO;
            } else {
                is_moving = true;
            }

            let inside = posed.home.frame.inverse() * spring.away;
            let give = |x: f32, most: f32| x / (1.0 + x.abs() / most);
            let size = posed.radius.max(1e-6);
            let flat = inside.with_z(0.0);
            let slide = flat / (1.0 + flat.length() / (FARTHEST * size));
            let most = if inside.z > 0.0 && plate.is_buried() {
                OUTWARD_BURIED
            } else {
                OUTWARD
            };
            let rise = give(inside.z / plate.thickness, most);
            spring.shift = Shift {
                slide,
                turn: Vec3::Z * (TURN * slide.x / size),
                rise,
                swell: 0.0,
            };
            self.springs.insert(plate.name.clone(), spring);
        }
        is_moving
    }

    /// Puts everything back where it belongs.
    pub fn stop(&mut self) {
        self.springs.clear();
    }

    pub(crate) fn of(&self, plate: &str) -> Shift {
        self.springs
            .get(plate)
            .map_or_else(Shift::default, |spring| spring.shift)
    }
}

impl Spring {
    /// Follows the exact path of a damped spring, so that long frames do no harm.
    fn swing(&mut self, loose: f32, seconds: f32) {
        let much = loose.clamp(0.0, 1.0).sqrt();
        let between = |[a, b]: [f32; 2]| a + (b - a) * much;
        let (pace, damping) = (between(PACE), between(DAMPING).min(0.999));
        let fade = damping * pace;
        let swing = pace * (1.0 - damping * damping).sqrt();
        let (sin, cos) = (swing * seconds).sin_cos();
        let left = (-fade * seconds).exp();
        let push = (self.speed + self.away * fade) / swing;
        let away = (self.away * cos + push * sin) * left;
        self.speed = (push * cos - self.away * sin) * (swing * left) - away * fade;
        self.away = away;
    }
}
