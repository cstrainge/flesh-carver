//! When to think of the next picture while the graphics card is still at the last one.

use std::time::{Duration, Instant};

/// Knows about how long the card takes for a picture, and this program for all that comes before
/// one. The next step starts just in time to have a picture ready when the card is done with the
/// last. So neither waits for the other, and still no picture waits in a queue, where it would
/// only get older.
#[derive(Default)]
pub struct Ahead {
    /// When the card started on the last picture, as far as anyone can tell.
    since: Option<Instant>,
    card: Average,
    step: Average,
}

/// How much longer than the card a step may take to be made while the card draws. The last
/// picture shows only after such a step, so a long one waits until that is on the screen.
const LONGEST: f32 = 1.0;

impl Ahead {
    /// Whether to start on the next one now, with that many images still ahead on the card. Ask
    /// it once for each picture of the window.
    pub fn is_due(&self, now: Instant, images: usize) -> bool {
        match (images, self.since, self.card.0, self.step.0) {
            (0, ..) => true,
            (1, Some(since), Some(card), Some(step)) => {
                step <= card.mul_f32(LONGEST) && now + step >= since + card
            }
            _ => false,
        }
    }

    /// A step is over, and its picture was handed to the card. The step took that long without
    /// what it waited for the card. `images` were still ahead of it.
    pub fn sent(&mut self, now: Instant, step: Duration, images: usize) {
        self.step.add(step);
        if images == 0 {
            self.since = Some(now);
        }
    }

    /// The card is done with a picture, and has `images` more.
    pub fn done(&mut self, now: Instant, images: usize) {
        if let Some(since) = self.since.take() {
            self.card.add(now.saturating_duration_since(since));
        }
        self.since = (images > 0).then_some(now);
    }
}

/// Goes along with what it is told, but not with every hiccup.
#[derive(Default)]
struct Average(Option<Duration>);

impl Average {
    fn add(&mut self, time: Duration) {
        self.0 = Some(match self.0 {
            Some(before) => before.mul_f32(0.6) + time.mul_f32(0.4),
            None => time,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    /// Goes on for three seconds on a screen that shows 60 pictures a second, with steps and
    /// pictures that take this long. Returns how many pictures there were in the last two, and
    /// how old the oldest was when it was done, counted from when the hand was last heard.
    fn run(step: Duration, card: Duration) -> (usize, Duration) {
        let start = Instant::now();
        let mut ahead = Ahead::default();
        // When the hand was heard for each picture on its way, and when it is done.
        let mut on_the_way: Vec<(Instant, Instant)> = Vec::new();
        let (mut count, mut oldest) = (0, Duration::ZERO);
        let mut now = start;
        while now < start + ms(3000) {
            let done = on_the_way.iter().filter(|(_, done)| *done <= now).count();
            for (heard, at) in on_the_way.drain(..done).collect::<Vec<_>>() {
                if at > start + ms(1000) {
                    count += 1;
                    oldest = oldest.max(at - heard);
                }
            }
            for left in (0..done).rev() {
                ahead.done(now, on_the_way.len() + left);
            }
            assert!(on_the_way.len() <= 2, "more would only queue up");
            if ahead.is_due(now, on_the_way.len()) {
                let heard = now;
                now += step;
                let from = on_the_way.last().map_or(now, |(_, done)| now.max(*done));
                let images = on_the_way.iter().filter(|(_, done)| *done > now).count();
                on_the_way.push((heard, from + card));
                ahead.sent(now, step, images);
            }
            now += Duration::from_micros(16_667);
        }
        (count, oldest)
    }

    #[test]
    fn a_step_and_a_picture_go_on_at_once() {
        // One after the other that would be 14 a second, and at best 20.
        let (count, oldest) = run(ms(40), ms(100));
        assert!(count >= 17, "{count}");
        // As old as they would be one after the other, and the time to notice.
        assert!(oldest < ms(40 + 100 + 35), "{oldest:?}");
    }

    #[test]
    fn long_steps_wait_until_the_last_picture_shows() {
        let (count, oldest) = run(ms(200), ms(50));
        assert!(count >= 7, "{count}");
        assert!(oldest < ms(200 + 50 + 35), "{oldest:?}");
    }

    #[test]
    fn light_ones_are_as_quick_as_the_screen() {
        let (_, oldest) = run(ms(2), ms(5));
        assert!(oldest < ms(2 + 5 + 35), "{oldest:?}");
    }
}
