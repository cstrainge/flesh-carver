//! Cuts an image into strips that the graphics card finishes quickly. Some cards give up and
//! start over when one piece of work takes too long, which takes other programs down as well.

use std::{cell::Cell, ops::Range, time::Duration};

/// How many milliseconds a strip may take.
const BUDGET: f32 = 25.0;
/// What a sample is taken to cost in milliseconds before any has been timed. More than on any
/// card so far.
const UNKNOWN: f32 = 1e-3;
/// Even a few pixels can take as long as this many times as many, because they are drawn side
/// by side. So more strips than this would only make the image late.
const MOST_STRIPS: u32 = 16;
/// How much cheaper than the last image the next one may be taken to be. There may be
/// nothing in this one, and a creature in the next.
const MOST_GAIN: f32 = 2.0;

/// How many times as long a heavy creature takes as a light one.
const MOST_HEAVIER: f32 = 30.0;

/// Remembers how long the last strips took.
pub struct Strips {
    /// The most milliseconds for each sample.
    cost: Cell<f32>,
    /// The same for the image under way.
    here: Cell<f32>,
}

impl Strips {
    pub fn new() -> Self {
        Self {
            cost: Cell::new(UNKNOWN),
            here: Cell::new(0.0),
        }
    }

    /// The rows of the next strip of an image with this many `[columns, rows]`, and this many
    /// samples along each side of a pixel.
    pub fn next(&self, first: u32, [columns, rows]: [u32; 2], samples: u32) -> Range<u32> {
        if first == 0 {
            self.here.set(0.0);
        }
        let row = columns as f32 * (samples * samples) as f32 * self.cost.get();
        let least = rows.div_ceil(MOST_STRIPS);
        let count = ((BUDGET / row) as u32).max(least);
        let end = first.saturating_add(count).min(rows);
        // No sliver at the end.
        let end = if rows - end < least / 2 { rows } else { end };
        first..end
    }

    /// A strip with this many samples took that long.
    pub fn learn(&self, samples: f32, took: Duration) {
        let cost = 1000.0 * took.as_secs_f32() / samples.max(1.0);
        self.here.set(self.here.get().max(cost));
        // The strips above it can have had nothing in them, so these only get lower for now.
        self.cost.set(self.cost.get().max(cost));
    }

    /// All strips of the image have been drawn.
    pub fn finish(&self) {
        let cost = self.cost.get() / MOST_GAIN;
        self.cost.set(cost.max(self.here.get()));
    }

    /// There is another creature now, which may take much longer.
    pub fn doubt(&self) {
        let cost = self.cost.get();
        self.cost.set(cost.max(UNKNOWN.min(cost * MOST_HEAVIER)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [u32; 2] = [2560, 1600];

    /// Draws an image where a sample in a row costs this many milliseconds, and returns how
    /// long each strip took.
    fn image(strips: &Strips, samples: u32, cost: impl Fn(u32) -> f32) -> Vec<f32> {
        let mut took = Vec::new();
        let mut row = 0;
        while row < SIZE[1] {
            let rows = strips.next(row, SIZE, samples);
            assert_eq!(rows.start, row);
            assert!(rows.end > row);
            row = rows.end;
            let across = (SIZE[0] * samples * samples) as f32;
            let time: f32 = rows.clone().map(|row| across * cost(row)).sum();
            strips.learn(
                across * rows.len() as f32,
                Duration::from_secs_f32(time / 1000.0),
            );
            took.push(time);
        }
        strips.finish();
        took
    }

    #[test]
    fn a_light_image_soon_takes_one_strip() {
        let strips = Strips::new();
        for _ in 0..12 {
            image(&strips, 1, |_| 1e-6);
        }
        assert_eq!(image(&strips, 1, |_| 1e-6).len(), 1);
    }

    #[test]
    fn no_strip_of_a_heavy_one_takes_long() {
        // Nothing in the upper half, and then two seconds of creature, or eight.
        let heavy = |row| if row < 800 { 1e-6 } else { 1e-3 };
        let strips = Strips::new();
        for samples in [1, 1, 2, 1, 1] {
            let most = image(&strips, samples, heavy);
            let most = most.into_iter().fold(0.0, f32::max);
            assert!(most < 1100.0, "{most} ms");
        }
    }

    #[test]
    fn another_creature_starts_with_care() {
        let strips = Strips::new();
        for _ in 0..12 {
            image(&strips, 1, |_| 1e-6);
        }
        strips.doubt();
        assert!(image(&strips, 1, |_| 1e-5).len() > 3);
    }
}
