//! How smooth it is.

use std::{collections::VecDeque, time::Instant};

/// Frames further apart than this are separate movements, not a slow one. In
/// milliseconds.
const PAUSE: f32 = 250.0;

/// The latest frames, in milliseconds.
#[derive(Default)]
pub struct Timing {
    last: Option<Instant>,
    /// From one frame to the next.
    gaps: VecDeque<f32>,
    /// How long drawing kept the window's thread busy, waiting for a free image included.
    busy: VecDeque<f32>,
    /// From drawing the creature to showing it, where that is known.
    late: VecDeque<f32>,
}

impl Timing {
    pub fn add(&mut self, start: Instant, late: Option<f32>) {
        self.late.extend(late);
        const KEPT: usize = 2000;
        let since = |at: Instant| at.elapsed().as_secs_f32() * 1e3;
        self.busy.push_back(since(start));
        if let Some(last) = self.last.replace(start) {
            let gap = (start - last).as_secs_f32() * 1e3;
            if gap < PAUSE {
                self.gaps.push_back(gap);
            }
        }
        for times in [&mut self.gaps, &mut self.busy, &mut self.late] {
            if times.len() > KEPT {
                times.pop_front();
            }
        }
    }

    /// The frame rate over the last second or so.
    pub fn rate(&self) -> f32 {
        let recent: Vec<f32> = self.gaps.iter().rev().take(60).copied().collect();
        if recent.is_empty() {
            return 0.0;
        }
        1e3 * recent.len() as f32 / recent.iter().sum::<f32>()
    }

    pub fn report(&self) -> String {
        format!(
            "{} frames\nbetween frames: {}\nthread busy:    {}\ndrawn to shown: {}",
            self.busy.len(),
            spread(&self.gaps),
            spread(&self.busy),
            spread(&self.late)
        )
    }
}

fn spread(times: &VecDeque<f32>) -> String {
    let mut times: Vec<f32> = times.iter().copied().collect();
    if times.is_empty() {
        return "nothing measured".into();
    }
    times.sort_by(f32::total_cmp);
    let at = |part: f32| times[((times.len() - 1) as f32 * part) as usize];
    format!(
        "median {:.1} ms, 95% {:.1} ms, 99% {:.1} ms, worst {:.1} ms",
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0)
    )
}
