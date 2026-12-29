//! Cuts an image into pieces that the graphics card finishes quickly. Cards give up and start
//! over when one piece of work takes too long, which takes other programs down as well.

use std::{cell::Cell, time::Duration};

/// How many milliseconds a piece should take.
const BUDGET: f32 = 25.0;
/// On some cards a few pixels take as long as many, because they are drawn side by side. So
/// pieces do not get smaller than this share of the image, unless they take too long.
const FEWEST: f32 = 16.0;
const TOO_LONG: f32 = 100.0;
/// How many samples to start with when it is not known how long any of them takes, and the most
/// until a whole image has been drawn. The first pieces may have nothing in them.
const FIRST: f32 = 4096.0;
const MOST_FIRST: f32 = 65536.0;
/// How much larger than the last one the next one may be.
const MOST_GAIN: f32 = 2.0;
/// The rows of a piece that is not as wide as the image, and the fewest columns.
const BAND: u32 = 8;

/// Remembers how long the last pieces took.
pub struct Strips {
    /// How many samples a piece may have.
    most: Cell<f32>,
    /// The most milliseconds that a piece of this image took, out of those of about that size.
    longest: Cell<f32>,
    is_new: Cell<bool>,
}

/// A part of an image: its corner, and how many columns and rows it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub corner: [u32; 2],
    pub size: [u32; 2],
}

impl Piece {
    pub fn is_first(&self) -> bool {
        self.corner == [0; 2]
    }

    /// Whether it is the last one of an image of this size.
    pub fn is_last(&self, image: [u32; 2]) -> bool {
        (0..2).all(|i| self.corner[i] + self.size[i] == image[i])
    }

    pub fn samples(&self, on_side: u32) -> f32 {
        self.size[0] as f32 * self.size[1] as f32 * (on_side * on_side) as f32
    }
}

impl Strips {
    pub fn new() -> Self {
        Self {
            most: Cell::new(FIRST),
            longest: Cell::new(0.0),
            is_new: Cell::new(true),
        }
    }

    /// Whether no image has been drawn yet, so that each piece has to be timed.
    pub fn is_new(&self) -> bool {
        self.is_new.get()
    }

    /// The next piece of an image with this many `[columns, rows]`, and this many samples along
    /// each side of a pixel. `done` says how far it has got: it starts at 0, and there is no
    /// next piece once the image is finished.
    pub fn next(&self, done: &mut u32, size: [u32; 2], on_side: u32) -> Option<Piece> {
        let [columns, rows] = size;
        if *done >= columns * rows {
            return None;
        }
        let each = (on_side * on_side) as f32;
        let row = columns as f32 * each;
        let samples = self.most.get();
        let [x, y] = [*done % columns, *done / columns];
        let left = rows - y;
        let whole = (samples / row).min(left as f32) as u32;
        let piece = if x == 0 && whole >= BAND.min(left) {
            // No sliver at the end.
            let whole = if left - whole < BAND { left } else { whole };
            Piece {
                corner: [0, y],
                size: [columns, whole],
            }
        } else {
            let high = BAND.min(left);
            let wide = (samples / (each * high as f32)).min(columns as f32) as u32;
            Piece {
                corner: [x, y],
                size: [wide.max(BAND).min(columns - x), high],
            }
        };
        let across = x + piece.size[0];
        *done = if across < columns {
            y * columns + across
        } else {
            (y + piece.size[1]) * columns
        };
        Some(piece)
    }

    /// A piece with this many samples took that long.
    pub fn learn(&self, samples: f32, took: Duration) {
        let took = 1000.0 * took.as_secs_f32();
        let most = self.most.get();
        if took > TOO_LONG {
            self.most
                .set((0.7 * samples.min(most) * TOO_LONG / took).max(FIRST / 16.0));
            self.longest.set(TOO_LONG);
        } else if samples > 0.5 * most {
            self.longest.set(self.longest.get().max(took));
            if self.is_new() && took < 0.5 * TOO_LONG {
                self.most.set((MOST_GAIN * most).min(MOST_FIRST));
            }
        }
    }

    /// The last image took that long, which had this many samples. Nobody timed its pieces.
    pub fn learn_all(&self, samples: f32, took: Duration) {
        let pieces = (samples / self.most.get()).ceil().max(1.0);
        // All of the creature may be in a few of them.
        let took = took.mul_f32((4.0 / pieces).min(1.0));
        self.learn(samples / pieces, took);
        self.finish(samples);
    }

    /// All of an image with this many samples has been drawn.
    pub fn finish(&self, samples: f32) {
        self.is_new.set(false);
        let longest = self.longest.take().max(1e-3);
        if longest >= TOO_LONG {
            return;
        }
        let most = self.most.get();
        let grown = |to: f32| most * (to / longest).min(MOST_GAIN);
        let least = grown(TOO_LONG).min(samples / FEWEST);
        self.most.set(grown(BUDGET).max(least).min(1e9));
    }

    /// There is something else to see now, which may take much longer.
    pub fn doubt(&self) {
        self.most.set(self.most.get().min(FIRST));
        self.longest.set(0.0);
        self.is_new.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [u32; 2] = [2560, 1600];

    /// Draws an image where a sample costs as many milliseconds as its row says, and returns how
    /// long each piece took. Each takes at least `floor`.
    fn image(strips: &Strips, on_side: u32, floor: f32, cost: impl Fn(u32) -> f32) -> Vec<f32> {
        let mut took = Vec::new();
        let mut done = 0;
        let mut seen = 0;
        while let Some(piece) = strips.next(&mut done, SIZE, on_side) {
            seen += piece.size[0] * piece.size[1];
            assert!(piece.corner[0] + piece.size[0] <= SIZE[0]);
            let rows = piece.corner[1]..piece.corner[1] + piece.size[1];
            assert!(rows.end <= SIZE[1]);
            let across = (piece.size[0] * on_side * on_side) as f32;
            let time = floor + rows.map(|row| across * cost(row)).sum::<f32>();
            strips.learn(
                piece.samples(on_side),
                Duration::from_secs_f32(time / 1000.0),
            );
            took.push(time);
        }
        assert_eq!(seen, SIZE[0] * SIZE[1], "each pixel once");
        strips.finish((seen * on_side * on_side) as f32);
        took
    }

    fn longest(took: &[f32]) -> f32 {
        took.iter().copied().fold(0.0, f32::max)
    }

    #[test]
    fn a_light_image_soon_takes_one_piece() {
        let strips = Strips::new();
        for _ in 0..8 {
            image(&strips, 1, 0.0, |_| 1e-6);
        }
        assert_eq!(image(&strips, 1, 0.0, |_| 1e-6).len(), 1);
    }

    #[test]
    fn no_piece_of_a_heavy_one_takes_long() {
        // Nothing in the upper half, and then up to a minute of creature.
        for heavy in [1e-5, 1e-4, 1e-3, 1e-2] {
            let strips = Strips::new();
            for on_side in [1, 1, 3, 2, 1, 1, 1] {
                let cost = |row| if row < 800 { 1e-7 } else { heavy };
                let most = longest(&image(&strips, on_side, 0.0, cost));
                assert!(most < 1000.0, "{most} ms at {heavy}");
            }
        }
    }

    #[test]
    fn a_card_that_is_slow_with_few_pixels_gets_large_pieces() {
        // About what an A18 Pro needs.
        let strips = Strips::new();
        for _ in 0..6 {
            image(&strips, 1, 45.0, |_| 1.2e-4);
        }
        let took = image(&strips, 1, 45.0, |_| 1.2e-4);
        assert!(took.len() <= 20, "{} pieces", took.len());
        assert!(longest(&took) < 1.5 * TOO_LONG, "{} ms", longest(&took));
    }

    #[test]
    fn another_creature_starts_with_care() {
        let strips = Strips::new();
        for _ in 0..8 {
            image(&strips, 1, 0.0, |_| 1e-6);
        }
        strips.doubt();
        let most = longest(&image(&strips, 1, 0.0, |_| 1e-3));
        assert!(most < 1.5 * TOO_LONG, "{most} ms");
    }
}
