use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How many milliseconds the creature may take to draw while it moves. The rest of a 60th of
/// a second is for everything else.
const BUDGET: f32 = 10.0;
/// Coarser than this it is hard to see what one is doing.
const LEAST: f32 = 0.35;

/// Decides how sharp the creature is while it moves, going by how long it took to draw
/// before, so that it keeps up with the hand.
pub struct Pace {
    share: f32,
    clock: Option<Clock>,
}

/// Asks the graphics card when it started on an image and when it was done.
struct Clock {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    readback: wgpu::Buffer,
    /// Milliseconds.
    tick: f32,
    /// The share of the last image that was timed, and how many samples it had. None if none
    /// is under way.
    timed: Option<(f32, f32)>,
    is_ready: Arc<AtomicBool>,
}

const BYTES: u64 = 2 * wgpu::QUERY_SIZE as u64;

impl Pace {
    /// On a card that cannot tell the time everything stays sharp. Otherwise it starts out
    /// coarse, because the first image can be of anything.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let has_clock = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("clock"),
                size: BYTES,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let clock = has_clock.then(|| Clock {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("clock"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            readback: buffer(wgpu::BufferUsages::MAP_READ),
            tick: queue.get_timestamp_period() * 1e-6,
            timed: None,
            is_ready: Arc::default(),
        });
        let share = if has_clock { LEAST } else { 1.0 };
        Self { share, clock }
    }

    pub(crate) fn has_clock(&self) -> bool {
        self.clock.is_some()
    }

    /// How many of the pixels along each side to draw while something moves.
    pub fn share(&self) -> f32 {
        self.share
    }

    /// Where to note when the next image starts (0) and is done (1), unless the last one is
    /// still being timed.
    pub(crate) fn queries(&self) -> Option<&wgpu::QuerySet> {
        let clock = self.clock.as_ref().filter(|clock| clock.timed.is_none())?;
        Some(&clock.queries)
    }

    /// Call after the pass that notes when it is done, before that is submitted.
    pub(crate) fn stop(&self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(clock) = &self.clock
            && clock.timed.is_none()
        {
            encoder.resolve_query_set(&clock.queries, 0..2, &clock.resolved, 0);
            encoder.copy_buffer_to_buffer(&clock.resolved, 0, &clock.readback, 0, BYTES);
        }
    }

    /// Call after it was submitted, with the share of the pixels it drew along each side
    /// and how many samples that made.
    pub(crate) fn submitted(&mut self, share: f32, samples: f32) {
        if let Some(clock) = &mut self.clock
            && clock.timed.is_none()
        {
            clock.timed = Some((share, samples));
            let is_ready = clock.is_ready.clone();
            clock
                .readback
                .map_async(wgpu::MapMode::Read, .., move |result| {
                    is_ready.store(result.is_ok(), Ordering::Release);
                });
        }
    }

    /// An image with this share of the pixels along each side took that long. For one that was
    /// waited for.
    pub(crate) fn took(&mut self, share: f32, time: Duration) {
        self.share = next_share(self.share, share, 1000.0 * time.as_secs_f32());
    }

    /// Learns from the last image that was timed, if the card is done with it. Returns how
    /// many samples it had and how long it took.
    pub(crate) fn learn(&mut self) -> Option<(f32, Duration)> {
        let clock = self.clock.as_mut()?;
        if !clock.is_ready.swap(false, Ordering::Acquire) {
            return None;
        }
        let (share, samples) = clock.timed.take()?;
        let ticks = clock.readback.get_mapped_range(..);
        let ticks = ticks.map(|bytes| bytemuck::pod_read_unaligned::<[u64; 2]>(&bytes));
        clock.readback.unmap();
        let ticks = ticks.ok()?;
        let took = ticks[1].saturating_sub(ticks[0]) as f32 * clock.tick;
        self.share = next_share(self.share, share, took);
        Some((samples, Duration::from_secs_f32(took / 1000.0)))
    }
}

/// What to go on with if it is at `now`, and an image with `share` took this many
/// milliseconds.
fn next_share(now: f32, share: f32, took: f32) -> f32 {
    let fits = share * (BUDGET / took.max(0.01)).sqrt();
    let fits = fits.clamp(LEAST, 1.0);
    // Small changes would only make it shimmer. Getting sharper can take a few images.
    if fits < 0.93 * now {
        fits
    } else if fits > 1.15 * now || fits == 1.0 {
        (now * 1.1).min(fits)
    } else {
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goes on for a while with a creature that takes this long when it is sharp.
    fn settled(mut share: f32, sharp: f32) -> f32 {
        for _ in 0..60 {
            share = next_share(share, share, sharp * share * share);
        }
        share
    }

    #[test]
    fn a_light_creature_stays_sharp() {
        assert_eq!(settled(1.0, 9.0), 1.0);
        assert_eq!(settled(0.4, 5.0), 1.0);
    }

    #[test]
    fn a_heavy_one_gets_as_coarse_as_it_has_to() {
        for start in [0.35, 0.6, 1.0] {
            let share = settled(start, 40.0);
            let took = 40.0 * share * share;
            assert!((7.0..=11.6).contains(&took), "{took} ms from {start}");
        }
        assert_eq!(settled(1.0, 5000.0), LEAST);
    }

    #[test]
    fn it_does_not_flicker_between_two() {
        let share = settled(1.0, 30.0);
        assert_eq!(next_share(share, share, 30.0 * share * share), share);
    }
}
