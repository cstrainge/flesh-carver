//! What a brush leaves behind each time it touches down: a shape, how close together they are, and
//! how much they differ from each other.
//!
//! The shapes and the ways to vary them are after `alphas.rs`, `brush.rs`, `stroke.rs` and
//! `presets.rs` in `crates/paint/src` of TextureCraft, at 74f6d77:
//! <https://github.com/storytold/texturecraft>. It comes under MIT or Apache-2.0, see
//! `THIRD-PARTY.md`. Lines are thicker here, because a creature has no texture to paint in.

use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::noise;

/// The shape that a brush for paint leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Stamp {
    #[default]
    Round,
    Square,
    /// Bristles that run along the stroke.
    Bristles,
    Sponge,
    Spray,
    Grunge,
    Cloud,
    Splatter,
    Scratches,
    Chips,
    Cracks,
    Fur,
    Stitches,
}

impl Stamp {
    /// Each with its word in the creature's file and what it is called.
    pub const ALL: [(Self, &'static str, &'static str); 13] = [
        (Self::Round, "round", "Round"),
        (Self::Square, "square", "Square"),
        (Self::Bristles, "bristles", "Bristles"),
        (Self::Sponge, "sponge", "Sponge"),
        (Self::Spray, "spray", "Spray"),
        (Self::Grunge, "grunge", "Grunge"),
        (Self::Cloud, "cloud", "Cloud"),
        (Self::Splatter, "splatter", "Splatter"),
        (Self::Scratches, "scratches", "Scratches"),
        (Self::Chips, "chips", "Chips"),
        (Self::Cracks, "cracks", "Cracks"),
        (Self::Fur, "fur", "Fur"),
        (Self::Stitches, "stitches", "Stitches"),
    ];

    pub fn word(self) -> &'static str {
        let all = Self::ALL.iter();
        all.clone()
            .find(|(stamp, ..)| *stamp == self)
            .map_or("round", |(_, word, _)| word)
    }

    pub fn from_word(word: &str) -> Option<Self> {
        let mut all = Self::ALL.iter();
        all.find(|(_, own, _)| *own == word)
            .map(|(stamp, ..)| *stamp)
    }
}

/// How a brush for paint touches down. All but the seed go in hundredths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Tip {
    pub stamp: Stamp,
    /// How much of it is at full strength before it fades toward its edge.
    pub hardness: u8,
    /// How far apart the stamps are, next to how wide they are from side to side.
    pub spacing: u8,
    /// How far each one may be turned either way. At 100 it is half around.
    pub turn: u8,
    /// How much smaller some of them are.
    pub sizes: u8,
    /// How far off the stroke they may land, next to half of their width.
    pub scatter: u8,
    /// How much weaker some of them are.
    pub fading: u8,
    /// Which of the many ways to be random. Every stroke has its own.
    pub seed: u16,
    /// Whether it is a mirror image.
    pub is_flipped: bool,
}

impl Default for Tip {
    fn default() -> Self {
        Self {
            stamp: Stamp::Round,
            hardness: 20,
            spacing: 8,
            turn: 0,
            sizes: 0,
            scatter: 0,
            fading: 0,
            seed: 0,
            is_flipped: false,
        }
    }
}

/// One of the numbers in [`Tip`], and its word in the creature's file.
pub type TipNumber = (&'static str, fn(&mut Tip) -> &mut u8);

impl Tip {
    pub const NUMBERS: [TipNumber; 6] = [
        ("hard", |tip| &mut tip.hardness),
        ("apart", |tip| &mut tip.spacing),
        ("turned", |tip| &mut tip.turn),
        ("sized", |tip| &mut tip.sizes),
        ("strewn", |tip| &mut tip.scatter),
        ("fading", |tip| &mut tip.fading),
    ];

    /// Brushes to start from. The name and what it is good for come first.
    pub fn presets() -> [(&'static str, &'static str, Self); 14] {
        let tip = |stamp, [hardness, spacing, turn, sizes, scatter, fading]: [u8; 6]| Self {
            stamp,
            hardness,
            spacing,
            turn,
            sizes,
            scatter,
            fading,
            ..Self::default()
        };
        [
            ("Soft", "Fades out to its edge", Self::default()),
            (
                "Hard",
                "Full up to its edge",
                tip(Stamp::Round, [90, 8, 0, 0, 0, 0]),
            ),
            (
                "Dots",
                "A row of spots",
                tip(Stamp::Round, [85, 130, 0, 30, 0, 0]),
            ),
            (
                "Dry brush",
                "Bristles that run out of paint",
                tip(Stamp::Bristles, [55, 8, 0, 0, 0, 0]),
            ),
            (
                "Chalk",
                "Full of little holes",
                tip(Stamp::Sponge, [70, 60, 100, 20, 0, 20]),
            ),
            (
                "Spray",
                "Fine drops",
                tip(Stamp::Spray, [30, 50, 100, 30, 0, 30]),
            ),
            (
                "Grunge",
                "Ragged blotches",
                tip(Stamp::Grunge, [40, 50, 100, 40, 20, 30]),
            ),
            (
                "Clouds",
                "Soft, uneven tones",
                tip(Stamp::Cloud, [10, 40, 100, 30, 30, 40]),
            ),
            (
                "Splatter",
                "Blood, mud and anything else that splashes",
                tip(Stamp::Splatter, [90, 75, 100, 60, 90, 20]),
            ),
            (
                "Scratches",
                "Thin lines along the stroke",
                tip(Stamp::Scratches, [60, 60, 8, 20, 20, 30]),
            ),
            (
                "Chips",
                "Bits that broke off",
                tip(Stamp::Chips, [60, 80, 100, 50, 60, 0]),
            ),
            (
                "Cracks",
                "A net of dry cracks",
                tip(Stamp::Cracks, [60, 90, 100, 0, 0, 0]),
            ),
            (
                "Fur",
                "Short hairs along the stroke",
                tip(Stamp::Fur, [80, 35, 10, 20, 20, 30]),
            ),
            (
                "Stitches",
                "A seam along the stroke",
                tip(Stamp::Stitches, [90, 90, 0, 0, 0, 0]),
            ),
        ]
    }

    /// Whether it is like that preset, whatever its seed.
    pub fn is_like(&self, other: &Self) -> bool {
        let bare = |tip: &Self| Self {
            seed: 0,
            is_flipped: false,
            ..*tip
        };
        bare(self) == bare(other)
    }

    /// Whether no two of its stamps are the same.
    pub fn varies(&self) -> bool {
        [self.turn, self.sizes, self.scatter, self.fading] != [0; 4]
    }

    /// Whether it does no more than fade out from its middle, along an even line.
    pub(crate) fn is_plain(&self) -> bool {
        self.is_like(&Self {
            hardness: self.hardness,
            ..Self::default()
        })
    }

    /// Whether one touches down at the `i`th point of a stroke, whose points are `step` widths
    /// apart.
    pub(crate) fn lands_at(&self, i: usize, step: f32) -> bool {
        let every = (0.02 * f32::from(self.spacing) / step).round() as usize;
        i.is_multiple_of(every.max(1))
    }

    /// The one at the `i`th point of a stroke, `run` widths along it. `grain` is the smallest
    /// thing that can be seen, in widths.
    pub(crate) fn print(&self, i: usize, run: f32, grain: f32) -> Print {
        let own = u32::from(self.seed) << 12 ^ i as u32;
        let chance = |k: u32| noise::hash(own, k, 0x5EED);
        let much = |number: u8| f32::from(number) / 100.0;
        let either = |k: u32| 2.0 * chance(k) - 1.0;
        let turn = either(1) * much(self.turn) * PI;
        // Bristles stay where they are in the brush.
        let seed = match self.stamp {
            Stamp::Bristles => u32::from(self.seed),
            _ => own,
        };
        Print {
            stamp: self.stamp,
            hardness: much(self.hardness).min(0.99),
            size: 1.0 - 0.9 * much(self.sizes) * chance(2),
            aside: [either(3), either(4)].map(|by| by * much(self.scatter)),
            strength: 1.0 - much(self.fading) * chance(5),
            turn: turn.sin_cos(),
            side: if self.is_flipped { -1.0 } else { 1.0 },
            seed,
            run,
            grain: grain.max(0.02),
            lines: lines(self.stamp, seed),
        }
    }
}

/// One [`Stamp`] on its way to the skin.
#[derive(Clone, Debug)]
pub(crate) struct Print {
    stamp: Stamp,
    hardness: f32,
    /// Next to the width of the brush.
    pub size: f32,
    /// How far across and along the stroke it is off, in widths.
    pub aside: [f32; 2],
    pub strength: f32,
    turn: (f32, f32),
    /// -1 for a mirror image.
    pub side: f32,
    seed: u32,
    run: f32,
    grain: f32,
    /// The ends of each line in it, and how thick it is.
    lines: Vec<([f32; 2], [f32; 2], f32)>,
}

/// The lines or drops that a stamp is made of.
fn lines(stamp: Stamp, seed: u32) -> Vec<([f32; 2], [f32; 2], f32)> {
    let chance = |i: u32, k: u32| noise::hash(seed, i, k);
    match stamp {
        Stamp::Scratches => (0..12)
            .map(|i| {
                let [x, y] = [0, 1].map(|k| 1.3 * chance(i, k) - 0.65);
                let (dx, dy) = (0.35 * (chance(i, 2) - 0.5)).sin_cos();
                let half = 0.2 + 0.4 * chance(i, 3);
                let ends = [-half, half].map(|by| [x + by * dx, y + by * dy]);
                (ends[0], ends[1], 0.012 + 0.025 * chance(i, 4))
            })
            .collect(),
        Stamp::Splatter => (0..16)
            .map(|i| {
                let (sin, cos) = (TAU * chance(i, 0)).sin_cos();
                let far = 0.42 + 0.45 * chance(i, 1).powf(0.7);
                let at = [far * cos, far * sin];
                (at, at, 0.025 + 0.08 * chance(i, 2).powi(2))
            })
            .collect(),
        Stamp::Fur => (0..22)
            .map(|i| {
                let [x, y] = [1.4 * chance(i, 0) - 0.7, 1.0 * chance(i, 1) - 0.85];
                let long = 0.35 + 0.4 * chance(i, 2);
                let bend = 0.3 * (chance(i, 3) - 0.5);
                ([x, y], [x + bend, y + long], 0.02 + 0.02 * chance(i, 4))
            })
            .collect(),
        Stamp::Stitches => [-0.6, 0.0, 0.6]
            .map(|y| ([-0.3, y - 0.08], [0.3, y + 0.08], 0.07))
            .into(),
        _ => Vec::new(),
    }
}

impl Print {
    /// How much of the paint gets to a place `across` and `along` the stroke from its middle,
    /// both next to its own width, from 0 to 1.
    pub fn at(&self, across: f32, along: f32) -> f32 {
        let across = self.side * across;
        let (sin, cos) = self.turn;
        let (x, y) = (across * cos + along * sin, along * cos - across * sin);
        let seed = self.seed;
        let far = x.hypot(y);
        let fall = |far: f32| 1.0 - smooth(self.hardness, 1.0, far);
        // A shape from how far outside of it this is.
        let fill = |out: f32| (0.5 - out / self.grain).clamp(0.0, 1.0);
        let steps = |value: f32, from: f32, steep: f32| ((value - from) * steep).clamp(0.0, 1.0);
        let perlin = |p, octaves| noise::fbm(p, octaves, seed, noise::perlin);
        // Closest of all lines, with those that run out at their ends if they are `keen`.
        let drawn = |keen: fn(f32) -> f32| {
            let each = self.lines.iter().map(|(a, b, thick)| {
                let (out, t) = off_line([x, y], *a, *b);
                fill(out - thick * keen(t))
            });
            each.fold(0.0, f32::max)
        };
        match self.stamp {
            Stamp::Round => fall(far),
            // Its corners reach to the edge of a round one.
            Stamp::Square => fall(x.abs().max(y.abs()) * std::f32::consts::SQRT_2),
            Stamp::Bristles => {
                // They go on from one stamp to the next.
                let there = [9.0 * across, 0.7 * (self.run + along), 0.5];
                let thin = noise::value([25.0 * across, 1.6 * (self.run + along), 1.5], seed);
                fall(far) * steps(0.6 * noise::value(there, seed) + 0.4 * thin, 0.4, 5.0)
            }
            Stamp::Sponge => {
                let holes = noise::cellular([5.0 * x, 5.0 * y, 0.3], seed).0;
                let edge = far - 0.75 - 0.4 * (perlin([2.0 * x, 2.0 * y, 0.8], 3) - 0.5);
                fill(edge) * steps(holes, 0.25, 5.0) * fall(far)
            }
            Stamp::Spray => {
                let (near, _, id) = noise::cellular([6.0 * x, 6.0 * y, 0.5], seed);
                // Fewer of them toward the edge.
                let is_there = id < 0.75 * fall(far) + 0.03;
                let drop = 0.15 + 0.3 * (id * 37.0).fract();
                if is_there && far < 0.95 {
                    fill((near - drop) / 6.0)
                } else {
                    0.0
                }
            }
            Stamp::Grunge => fall(far) * steps(perlin([2.5 * x, 2.5 * y, 0.5], 5), 0.44, 8.0),
            Stamp::Cloud => fall(far) * steps(perlin([1.8 * x, 1.8 * y, 0.2], 4), 0.25, 2.0),
            Stamp::Splatter => {
                let (sin, cos) = (y / far.max(1e-6), x / far.max(1e-6));
                let edge = 0.36 + 0.4 * (perlin([1.5 * cos + 4.0, 1.5 * sin, 0.0], 3) - 0.5);
                fill(far - edge).max(drawn(|_| 1.0))
            }
            Stamp::Scratches => {
                let keen = |t: f32| (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt();
                drawn(keen) * fall(far)
            }
            Stamp::Chips => {
                let bent = 0.8 * (perlin([2.0 * x, 2.0 * y, 1.7], 3) - 0.5);
                let at = [2.2 * x + bent, 2.2 * y + bent, 0.5];
                let (near, next, id) = noise::cellular(at, seed);
                if id < 0.5 {
                    steps(next - near, 0.1, 8.0) * fall(far)
                } else {
                    0.0
                }
            }
            Stamp::Cracks => {
                let bent = perlin([2.0 * x, 2.0 * y, 5.0], 3) - 0.5;
                let at = [1.7 * x + bent, 1.7 * y + 0.7 * bent, 0.2];
                let (near, next, _) = noise::cellular(at, seed);
                let goes_on = steps(perlin([2.5 * x, 2.5 * y, 7.0], 3), 0.3, 6.0);
                (1.0 - smooth(0.05, 0.12, next - near)) * goes_on * fall(far)
            }
            Stamp::Fur => drawn(|t| 1.0 - t) * fall(far),
            Stamp::Stitches => drawn(|_| 1.0),
        }
    }
}

/// How far from a line a place is, and how far along that the nearest one is, from 0 to 1.
fn off_line(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let ([dx, dy], [x, y]) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((x * dx + y * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
    ((x - dx * t).hypot(y - dy * t), t)
}

fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stamp_leaves_something_and_stays_inside_its_circle() {
        for (stamp, word, _) in Stamp::ALL {
            assert_eq!(Stamp::from_word(word), Some(stamp));
            let tip = Tip {
                stamp,
                ..Tip::default()
            };
            let mut covered = 0.0;
            for i in 0..5 {
                let print = tip.print(i, i as f32, 0.02);
                for k in 0..1600 {
                    let [x, y] = [k % 40, k / 40].map(|k| (k as f32 + 0.5) / 20.0 - 1.0);
                    let much = print.at(x, y);
                    assert!((0.0..=1.0).contains(&much), "{word} {x} {y} {much}");
                    assert!(much == 0.0 || x.hypot(y) < 1.0, "{word} sticks out");
                    covered += much / 8000.0;
                }
            }
            assert!((0.02..0.8).contains(&covered), "{word} covers {covered}");
        }
    }

    #[test]
    fn a_mirror_image_is_one() {
        for (_, _, tip) in Tip::presets() {
            let flipped = Tip {
                is_flipped: true,
                ..tip
            };
            let [a, b] = [tip, flipped].map(|tip| tip.print(3, 0.5, 0.02));
            assert_eq!(a.at(0.3, 0.2), b.at(-0.3, 0.2));
            assert_eq!((a.size, a.aside, a.strength), (b.size, b.aside, b.strength));
        }
    }
}
