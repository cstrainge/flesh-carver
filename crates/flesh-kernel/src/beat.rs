use std::{f32::consts::TAU, sync::Arc};

/// A rhythm of its own, such as a breath or a pulse, for strings to listen to.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub name: Arc<str>,
    /// How long it takes to swell and sink again, in seconds.
    pub every: f32,
    /// How much it twitches, from 0 for a sleeper to 1 for something very wrong.
    pub nerves: f32,
}

impl Beat {
    /// The fastest and slowest, in seconds.
    pub const PACE: [f32; 2] = [0.3, 8.0];
    /// How many times per second the nerves change their mind.
    const TWITCHES: f32 = 5.0;

    /// How full it is after so many seconds: 0 is at rest and 1 is all the way. It
    /// starts at rest, and has been there forever.
    pub fn at(&self, seconds: f32) -> f32 {
        if seconds <= 0.0 {
            return 0.0;
        }
        let wave = 0.5 - 0.5 * (seconds / self.every.max(1e-3) * TAU).cos();
        let beat = (seconds * Self::TWITCHES) as u32;
        let t = seconds * Self::TWITCHES - beat as f32;
        let ease = t * t * (3.0 - 2.0 * t);
        let twitch = twitch(beat) * (1.0 - ease) + twitch(beat + 1) * ease;
        let nerves = self.nerves.clamp(0.0, 1.0);
        (wave * (1.0 - 0.6 * nerves) + 1.1 * nerves * twitch).min(1.0)
    }
}

/// How hard it twitches the `i`th time. It keeps still about half of the time.
fn twitch(i: u32) -> f32 {
    if i == 0 {
        return 0.0;
    }
    let mut hash = i.wrapping_mul(0x9E37_79B9);
    hash = (hash ^ (hash >> 15)).wrapping_mul(0x85EB_CA6B);
    hash = (hash ^ (hash >> 13)).wrapping_mul(0xC2B2_AE35);
    let chance = (hash >> 16) as f32 / 65535.0;
    ((chance - 0.55) / 0.45).max(0.0)
}

/// Where the beats are in a pose.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Rhythm {
    /// How long they have been going, in seconds. At 0 they all rest.
    pub seconds: f32,
    /// Those that are held where they are fullest.
    pub held: Vec<Arc<str>>,
}

impl Rhythm {
    pub fn of(&self, beat: &Beat, late: f32) -> f32 {
        if self.held.contains(&beat.name) {
            1.0
        } else {
            beat.at(self.seconds - late)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beat_starts_at_rest_and_never_jumps() {
        for nerves in [0.0, 0.5, 1.0] {
            let beat = Beat {
                name: "b".into(),
                every: 2.0,
                nerves,
            };
            assert_eq!(beat.at(0.0), 0.0);
            let values: Vec<f32> = (0..4000).map(|i| beat.at(i as f32 * 0.005)).collect();
            assert!(values.iter().all(|v| (0.0..=1.0).contains(v)));
            assert!(values.windows(2).all(|v| (v[1] - v[0]).abs() < 0.06));
            assert!(values.iter().any(|v| *v > 0.9), "{nerves}");
        }
    }
}
