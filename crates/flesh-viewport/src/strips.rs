//! Cuts an image into pieces that the graphics card finishes quickly. Cards give up and start
//! over when one piece of work takes too long, which takes other programs down as well.

use std::{cell::Cell, time::Duration};

/// A large piece that takes less than this has next to nothing in it, and one of the first ones
/// if it takes less than that: fast cards need less than one for those, full of creature.
const EMPTY: f32 = 2.0;
const EMPTY_FIRST: f32 = 0.4;
/// The fewest samples of a piece.
const FEWEST: f32 = 4096.0;
/// How many milliseconds a piece should take when the creature has just changed all over. Even
/// if it is now many times as dear, that is far from too long.
const SHORT: f32 = 25.0;

/// How much of an image a card can be asked for at once.
#[derive(Clone, Copy, Debug)]
struct Limits {
    /// Pieces that take less than so many milliseconds can be larger, and those that take more
    /// have to be smaller. A piece with a few slow rays in it takes up to 115 on some cards however
    /// small it is, so there has to be room for that.
    fast: f32,
    slow: f32,
    /// How many samples to start with when it is not known how long they take.
    first: f32,
    /// The most samples for a piece in the first image of something, where one with little in it
    /// may come before one that is all creature, and the most later on, unless pieces of that size
    /// are done in no time.
    most_first: f32,
    many: f32,
    /// The most ever.
    most: f32,
    /// How much of what a piece takes can be put down to waiting, which smaller ones do not cure.
    waiting: f32,
}

/// For a card of its own.
const OWN: Limits = Limits {
    fast: 100.0,
    slow: 200.0,
    first: 32768.0,
    most_first: 262_144.0,
    many: 524_288.0,
    most: MOST,
    waiting: 0.0,
};
/// For one that everything else on the screen waits for. On a small one, any piece takes about 50.
const SHARED: Limits = Limits {
    fast: 60.0,
    slow: 100.0,
    first: 8192.0,
    most_first: 65536.0,
    many: 131_072.0,
    most: 524_288.0,
    waiting: 0.0,
};
/// For an image that is drawn while nothing moves. The window stands still during each piece, and a
/// hand that goes on may not notice.
const BITES: Limits = Limits {
    fast: 16.0,
    slow: 40.0,
    first: 8192.0,
    most_first: 65536.0,
    many: 131_072.0,
    most: 524_288.0,
    waiting: 100.0,
};
/// Larger than any image.
const MOST: f32 = 1e9;
/// The most samples for a piece with more than one to a pixel. Next to a piece with nothing in it
/// there can be one where all rays graze the skin, and those take many times longer. Nobody waits
/// for such an image, so it does not have to be as fast as it could be.
const MOST_FINE: f32 = 16384.0;
/// The fewest pixels along the sides of a piece.
const LEAST_SIDE: u32 = 8;

/// Remembers how large the pieces can be. They are as large as possible, because each one costs
/// some time by itself.
pub struct Strips {
    limits: Limits,
    /// How many samples a piece may have.
    most: Cell<f32>,
    /// The most milliseconds that a piece of this image took.
    slowest: Cell<f32>,
    /// The same for the last image that was finished.
    before: Cell<f32>,
    /// The most samples that it may have for some time, going by pieces that were too slow.
    roof: Cell<f32>,
    /// How many samples the last piece had that was too slow, and how long it took.
    slow: Cell<Option<[f32; 2]>>,
    /// The milliseconds that a piece seems to take however small it is.
    waiting: Cell<f32>,
    /// How many rows the pieces have that go from side to side now.
    band: Cell<u32>,
    /// How many samples there were along each side of a pixel.
    on_side: Cell<u32>,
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

/// Software that draws in place of a card limits how long the loops of a few pixels next to each
/// other can take together, so cuts always go between the same pixels. Otherwise some of them would
/// come out differently from one image to the next.
fn whole(side: u32) -> u32 {
    side / LEAST_SIDE * LEAST_SIDE
}

impl Strips {
    /// For a card of its own, or one that the rest of the screen is drawn with too.
    pub fn new(is_shared: bool) -> Self {
        Self::within(if is_shared { SHARED } else { OWN })
    }

    /// For an image that the window draws a bit of whenever it has a moment.
    pub fn for_bites() -> Self {
        Self::within(BITES)
    }

    fn within(limits: Limits) -> Self {
        Self {
            limits,
            most: Cell::new(limits.first),
            slowest: Cell::new(0.0),
            before: Cell::new(MOST),
            slow: Cell::new(None),
            waiting: Cell::new(0.0),
            roof: Cell::new(limits.most),
            band: Cell::new(LEAST_SIDE),
            on_side: Cell::new(1),
            is_new: Cell::new(true),
        }
    }

    /// Whether no image has been drawn yet, so that each piece has to be timed.
    pub fn is_new(&self) -> bool {
        self.is_new.get()
    }

    /// The most samples for any piece of this kind of image.
    fn limit(&self) -> f32 {
        match self.on_side.get() {
            0 | 1 => self.limits.most,
            _ => self.limits.most.min(MOST_FINE),
        }
    }

    /// The next piece of an image with this many `[columns, rows]`, and this many samples along
    /// each side of a pixel. `done` says how far it has got: it starts at 0, and there is no
    /// next piece once the image is finished. Only one image can be under way.
    pub fn next(&self, done: &mut u32, size: [u32; 2], on_side: u32) -> Option<Piece> {
        let [columns, rows] = size;
        if *done >= columns * rows {
            return None;
        }
        if *done == 0 && on_side > self.on_side.replace(on_side) {
            // Samples close together take much longer on some cards than ones far apart.
            self.doubt();
        }
        let each = (on_side * on_side) as f32;
        let samples = self.most.get().min(self.limit());
        let [x, y] = [*done % columns, *done / columns];
        let left = rows - y;
        if x == 0 {
            // About square, because a creature is seldom as wide as the image, and a piece with
            // nothing but creature in it says more about how dear that is.
            let wide = columns as f32 * each;
            let high = if samples >= wide * LEAST_SIDE as f32 {
                samples / wide
            } else {
                (samples / each).sqrt()
            };
            let high = whole(high as u32).clamp(LEAST_SIDE.min(left), left);
            // No sliver at the end.
            let high = if left - high < LEAST_SIDE { left } else { high };
            self.band.set(high);
        }
        let high = self.band.get().min(left);
        let wide = whole((samples / (each * high as f32)) as u32);
        let wide = wide.clamp(LEAST_SIDE.min(columns - x), columns - x);
        let wide = if columns - x - wide < LEAST_SIDE {
            columns - x
        } else {
            wide
        };
        let across = x + wide;
        *done = if across < columns {
            y * columns + across
        } else {
            (y + high) * columns
        };
        Some(Piece {
            corner: [x, y],
            size: [wide, high],
        })
    }

    /// A piece with this many samples took that long.
    pub fn learn(&self, samples: f32, took: Duration) {
        let took = 1000.0 * took.as_secs_f32();
        self.slowest.set(self.slowest.get().max(took));
        let most = self.most.get();
        if took > self.limits.slow + self.waiting.get() {
            let last = self.slow.replace(Some([samples, took]));
            if let Some([larger, before]) = last
                && samples < 0.6 * larger
                && took > 0.7 * before
            {
                // That did not help, so it waits for something else.
                self.waiting.set(took.min(self.limits.waiting));
                self.most.set(larger);
                let roof = match self.limits.waiting > 0.0 {
                    // The others were not too large either.
                    true => self.limits.most,
                    false => self.roof.get().max(larger),
                };
                self.roof.set(roof);
            } else {
                self.most.set((0.5 * samples).max(FEWEST).min(most));
                // It would soon be too slow again.
                self.roof
                    .set(self.roof.get().min(0.7 * samples).max(FEWEST));
            }
        } else if self.is_new()
            && (EMPTY_FIRST..self.limits.fast + self.waiting.get()).contains(&took)
            && samples > 0.5 * most
        {
            // There is something in it, so the next ones will not take much longer.
            self.most
                .set((2.0 * most).min(self.limits.most_first.max(most)));
        }
    }

    /// The last image took that long, which had this many samples. Nobody timed its pieces.
    pub fn learn_all(&self, samples: f32, took: Duration) {
        let pieces = (samples / self.most.get()).ceil().max(1.0);
        // All of the creature may be in a few of them.
        self.learn(samples / pieces, took.mul_f32((4.0 / pieces).min(1.0)));
        self.finish();
    }

    /// All of an image has been drawn. Only now is it known that no piece is slow.
    pub fn finish(&self) {
        self.is_new.set(false);
        let slowest = self.slowest.take();
        // One with next to nothing in it says nothing about the creature.
        self.before
            .set(if slowest < EMPTY { MOST } else { slowest });
        // Something else may have held that piece up.
        self.roof.set((1.2 * self.roof.get()).min(self.limits.most));
        let most = self.most.get();
        // Never by much, because the next image may have more creature in it. One with next to
        // nothing in it says nothing about that, and does not need larger pieces either.
        let fast = self.limits.fast + self.waiting.get();
        let can_grow = if most < self.limits.many {
            slowest < fast
        } else {
            (EMPTY..0.8 * fast).contains(&slowest)
        };
        // No piece can take less than it waits.
        self.waiting.set(self.waiting.get().min(slowest));
        if can_grow {
            // Larger ones than there were may take any time.
            let most = (2.0 * most).min(self.limit().max(most));
            self.most.set(most.min(self.roof.get()));
        }
    }

    /// The same creature has changed all over, which may take somewhat longer.
    pub fn doubt_a_little(&self) {
        // What was seen a moment ago says how much room there is, so that a stroke or a pull does
        // not start over with small pieces.
        let part = (SHORT / self.before.get()).min(1.0);
        let most = self.most.get();
        self.most
            .set(most.min(self.limits.most_first.max(part * most)));
        // Nothing has been drawn in between if it changes again.
        self.before.set(part * self.before.get());
        self.is_new.set(true);
    }

    /// There is something else to see now, which may take much longer.
    pub fn doubt(&self) {
        self.most.set(self.most.get().min(self.limits.first));
        self.slowest.set(0.0);
        self.before.set(MOST);
        self.slow.set(None);
        self.waiting.set(0.0);
        self.roof.set(self.limits.most);
        self.is_new.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [u32; 2] = [2560, 1600];

    /// Draws an image where a sample costs as many milliseconds as `cost` says for its column
    /// and row, and returns how long each piece took. Each takes at least `setup`.
    fn image(
        strips: &Strips,
        on_side: u32,
        setup: f32,
        cost: impl Fn(u32, u32) -> f32,
    ) -> Vec<f32> {
        let mut took = Vec::new();
        let mut done = 0;
        let mut seen = 0;
        while let Some(piece) = strips.next(&mut done, SIZE, on_side) {
            seen += piece.size[0] * piece.size[1];
            let [x, y] = piece.corner;
            let [across, down] = [x + piece.size[0], y + piece.size[1]];
            assert!(across <= SIZE[0] && down <= SIZE[1]);
            assert_eq!([x % LEAST_SIDE, y % LEAST_SIDE], [0; 2]);
            // Every eighth pixel will do.
            let spots = (y..down)
                .step_by(8)
                .flat_map(|row| (x..across).step_by(8).map(move |column| (column, row)));
            let (sum, count) = spots.fold((0.0, 0.0), |(sum, count), (column, row)| {
                (sum + cost(column, row), count + 1.0)
            });
            let time = setup + sum / count * piece.samples(on_side);
            strips.learn(
                piece.samples(on_side),
                Duration::from_secs_f32(time / 1000.0),
            );
            took.push(time);
        }
        assert_eq!(seen, SIZE[0] * SIZE[1], "each pixel once");
        strips.finish();
        took
    }

    fn longest(took: &[f32]) -> f32 {
        took.iter().copied().fold(0.0, f32::max)
    }

    #[test]
    fn a_light_image_soon_takes_few_pieces() {
        let strips = Strips::new(false);
        for _ in 0..8 {
            image(&strips, 1, 0.0, |_, _| 1e-6);
        }
        // Each of them takes next to nothing.
        assert!(image(&strips, 1, 0.0, |_, _| 1e-6).len() <= 8);
        let strips = Strips::new(false);
        for _ in 0..12 {
            image(&strips, 1, 0.0, |_, _| 5e-6);
        }
        assert!(image(&strips, 1, 0.0, |_, _| 5e-6).len() <= 2);
    }

    #[test]
    fn a_fast_card_soon_takes_few_pieces_and_keeps_to_them() {
        // About what an RTX 3060 needs for the sample arm.
        let cost = |column: u32, _| {
            if (900..1700).contains(&column) {
                2e-5
            } else {
                1e-7
            }
        };
        let strips = Strips::new(false);
        for _ in 0..5 {
            image(&strips, 1, 0.2, cost);
        }
        for _ in 0..4 {
            image(&strips, 1, 0.2, cost);
            // As when a stroke makes the clay thicker than it was.
            strips.doubt_a_little();
            let pieces = image(&strips, 1, 0.2, cost).len();
            assert!(pieces <= 6, "{pieces} pieces");
        }
        // Even one that has become ten times as dear is not too much at once.
        strips.doubt_a_little();
        let most = longest(&image(&strips, 1, 0.2, |x, y| 10.0 * cost(x, y)));
        assert!(most < 4.0 * OWN.fast, "{most} ms");
    }

    #[test]
    fn no_piece_of_a_heavy_one_takes_long() {
        // Nothing in the upper half, and then up to a minute of creature.
        for heavy in [1e-5, 1e-4, 1e-3, 1e-2] {
            let strips = Strips::new(false);
            for on_side in [1, 1, 3, 2, 1, 1, 1] {
                let cost = |_, row| if row < 800 { 1e-7 } else { heavy };
                let most = longest(&image(&strips, on_side, 0.0, cost));
                assert!(most < 4.0 * OWN.fast, "{most} ms at {heavy}");
            }
        }
    }

    #[test]
    fn pieces_grow_again_beside_the_creature() {
        // A card that takes a millisecond for anything, and a creature in the middle that is a
        // thousand times as dear as what is around it.
        let cost = |column: u32, row: u32| {
            let is_creature = (900..1700).contains(&column) && (400..1200).contains(&row);
            if is_creature { 2e-4 } else { 2e-7 }
        };
        let strips = Strips::new(false);
        for on_side in [3, 3, 1, 3] {
            let took = image(&strips, on_side, 1.0, cost);
            let all: f32 = took.iter().sum();
            let work = all - took.len() as f32;
            assert!(longest(&took) < 2.0 * OWN.fast, "{} ms", longest(&took));
            // Even the first time, when nothing is known until the creature comes. The pieces of
            // a fine one are never large, and after it they are still small.
            let least = (SIZE[0] * SIZE[1] * on_side * on_side) as f32 / MOST_FINE;
            assert!(
                (took.len() as f32) < 0.35 * work + 16.0 + 1.2 * least,
                "{} pieces for {work} ms",
                took.len()
            );
        }
    }

    #[test]
    fn a_card_that_is_slow_with_few_pixels_gets_large_pieces() {
        // About what an A18 Pro needs.
        let strips = Strips::new(false);
        for _ in 0..3 {
            image(&strips, 1, 45.0, |_, _| 1.2e-4);
        }
        let took = image(&strips, 1, 45.0, |_, _| 1.2e-4);
        assert!(took.len() <= 12, "{} pieces", took.len());
        assert!(longest(&took) < 2.5 * OWN.fast, "{} ms", longest(&took));
    }

    #[test]
    fn pieces_that_wait_for_slow_rays_stay_large() {
        // What an RTX 3060 did close up: anything with creature in it took 60 to 115 ms,
        // from 256 samples to 65,536.
        let strips = Strips::new(false);
        for round in 0..4 {
            let mut took = Vec::new();
            let mut done = 0;
            while let Some(piece) = strips.next(&mut done, [1600, 1000], 1) {
                let is_creature = piece.corner[0] + piece.size[0] > 500 && piece.corner[0] < 1100;
                let wait = 60.0 + (took.len() * 37 % 56) as f32;
                let samples = piece.samples(1);
                let time = if is_creature {
                    wait + 2e-4 * samples
                } else {
                    1.0
                };
                strips.learn(samples, Duration::from_secs_f32(time / 1000.0));
                took.push(time);
            }
            strips.finish();
            let all: f32 = took.iter().sum();
            assert!(
                took.len() < 60 && all < 4000.0,
                "{round}: {} pieces, {all} ms",
                took.len()
            );
            assert!(longest(&took) < 4.0 * OWN.fast, "{} ms", longest(&took));
        }
    }

    #[test]
    fn a_long_turn_close_up_never_falls_to_pieces() {
        // The same card over many images, with the creature somewhere else in each, and now
        // and then something that holds up a piece without any work in it.
        let strips = Strips::new(false);
        let mut luck = 1u32;
        let mut chance = || {
            luck = luck.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (luck >> 8) as f32 / (1 << 24) as f32
        };
        for round in 0..200 {
            let left = 300 + 7 * round % 700;
            let share = if round % 50 < 25 { 1.0 } else { 0.4 };
            let size = [1600.0 * share, 1000.0 * share].map(|n| n as u32);
            let (mut done, mut count, mut all) = (0, 0, 0.0);
            while let Some(piece) = strips.next(&mut done, size, 1) {
                let ends = piece.corner[0] + piece.size[0];
                let is_creature = ends > left && piece.corner[0] < left + 600;
                let samples = piece.samples(1);
                let mut time = 0.3;
                if is_creature {
                    time += 60.0 + 55.0 * chance() + 2e-4 * samples;
                }
                if chance() < 0.02 {
                    time += 250.0 * chance();
                }
                assert!(time < 700.0, "{round}: {time} ms for {samples} samples");
                strips.learn(samples, Duration::from_secs_f32(time / 1000.0));
                count += 1;
                all += time;
            }
            strips.finish();
            assert!(
                count < 80 && all < 6000.0,
                "{round}: {count} pieces, {all} ms"
            );
        }
    }

    #[test]
    fn soft_edges_and_a_creature_that_comes_into_view_are_no_surprise() {
        // What the dearest spots took on an RTX 3060: a sample of four in a pixel costs several
        // times as much as one by itself.
        let strips = Strips::new(false);
        for _ in 0..12 {
            image(&strips, 1, 0.3, |_, _| 2e-7);
        }
        for on_side in [1, 1, 2, 2, 1, 2, 1, 1, 2] {
            let cost = |column: u32, _| match (column > 800, on_side) {
                (false, _) => 2e-7,
                (_, 1) => 4e-4,
                _ => 1.2e-3,
            };
            let took = longest(&image(&strips, on_side, 0.3, cost));
            assert!(took < 4.0 * OWN.fast, "{on_side}: {took} ms");
        }
    }

    /// Everything else on the screen waits meanwhile, and macOS drops what takes too long.
    #[test]
    fn a_shared_card_is_never_held_up_for_long() {
        let strips = Strips::new(true);
        // As on a small chip: any piece takes a while, and the creature is dear.
        let creature = |x: u32, y: u32| {
            let is_there = (900..1700).contains(&x) && (300..1300).contains(&y);
            if is_there { 4e-4 } else { 1e-5 }
        };
        for turn in 0..40 {
            let took = image(&strips, 1, 45.0, creature);
            assert!(longest(&took) < 160.0, "{turn}: {}", longest(&took));
            assert!(took.len() < 600, "{turn}: {} pieces", took.len());
        }
        // The creature comes three times as close.
        strips.doubt();
        for turn in 0..40 {
            let took = image(&strips, 1, 45.0, |_, _| 1e-3);
            assert!(longest(&took) < 200.0, "{turn}: {}", longest(&took));
        }
    }

    #[test]
    fn a_hand_that_goes_on_never_waits_long_for_a_sharp_image() {
        let creature = |cost: f32| {
            move |x: u32, y: u32| {
                let is_there = (900..1700).contains(&x) && (300..1300).contains(&y);
                if is_there { cost } else { 1e-6 }
            }
        };
        // A body full of muscles on a fast card, and close up.
        for cost in [2e-4, 1e-3] {
            let strips = Strips::for_bites();
            for turn in 0..40 {
                let took = image(&strips, 1, 1.0, creature(cost));
                assert!(longest(&took) < 70.0, "{turn}: {}", longest(&took));
                assert!(took.len() < 900, "{turn}: {} pieces", took.len());
            }
        }
        // Where any piece takes longer than that, small ones would only add up.
        let strips = Strips::for_bites();
        for turn in 0..40 {
            let took = image(&strips, 1, 45.0, creature(4e-4));
            assert!(longest(&took) < 200.0, "{turn}: {}", longest(&took));
            assert!(
                turn < 10 || took.len() < 100,
                "{turn}: {} pieces",
                took.len()
            );
        }
    }

    #[test]
    fn an_edge_that_nothing_warns_of_is_no_danger() {
        // Seen on a real card: 28,800 samples along one edge took 321 ms, next to nothing.
        let edge = |x: u32, y: u32| {
            let is_edge = (840..1008).contains(&x) && (560..728).contains(&y);
            if is_edge { 1.1e-2 } else { 1e-5 }
        };
        let strips = Strips::new(false);
        for _ in 0..3 {
            let took = image(&strips, 3, 1.0, edge);
            assert!(longest(&took) < 300.0, "{}", longest(&took));
        }
    }

    #[test]
    fn another_creature_starts_with_care() {
        let strips = Strips::new(false);
        for _ in 0..3 {
            image(&strips, 1, 0.0, |_, _| 1e-6);
        }
        strips.doubt();
        let most = longest(&image(&strips, 1, 0.0, |_, _| 1e-3));
        assert!(most < 1.5 * OWN.fast, "{most} ms");
    }
}
