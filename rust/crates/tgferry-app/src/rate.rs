//! The speed and the time left of a run, as a moving average over about the last minute: a slow patch or a flood wait
//! shows at once instead of hiding in the average of the whole run.

use std::collections::VecDeque;
use std::time::Duration;

use tgferry_core::transfer::Progress;

/// How far back the average looks.
const WINDOW: Duration = Duration::from_secs(60);

/// The counters of one run at one moment.
#[derive(Debug, Clone, Copy, Default)]
struct Sample {
    at: Duration,
    bytes: u64,
    items: usize,
}

/// Samples of one run. The first base is the start of the run.
#[derive(Debug)]
pub(crate) struct Meter {
    samples: VecDeque<Sample>,
}

impl Meter {
    pub(crate) fn new() -> Self {
        Self {
            samples: VecDeque::from([Sample::default()]),
        }
    }

    /// Bytes per second over the window and the seconds left. The bytes decide when they are known; items decide for
    /// a plan of text only. `open_ended`: the total is not known yet (a page-by-page run), so no time left is told.
    pub(crate) fn estimate(
        &mut self,
        elapsed: Duration,
        p: &Progress,
        bytes_total: u64,
        open_ended: bool,
    ) -> (u64, Option<u32>) {
        let now = Sample {
            at: elapsed,
            bytes: p.bytes_run,
            items: p.forwarded + p.reuploaded,
        };
        self.samples.push_back(now);
        // The base is the newest sample that is already a window old (the oldest one while the run is younger).
        while self.samples.get(1).is_some_and(|s| s.at + WINDOW <= now.at) {
            self.samples.pop_front();
        }
        let base = self.samples.front().copied().unwrap_or_default();
        let secs = now.at.saturating_sub(base.at).as_secs_f64();
        let moved = now.items.saturating_sub(base.items);
        if secs < 0.5 || moved == 0 {
            return (0, None);
        }
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a display estimate: rounding is fine"
        )]
        {
            let speed = (now.bytes.saturating_sub(base.bytes) as f64 / secs).round() as u64;
            let left_bytes = bytes_total.saturating_sub(p.bytes_done);
            let left_items = p.total.saturating_sub(p.done);
            let eta = if speed > 0 && bytes_total > 0 {
                left_bytes as f64 / speed as f64
            } else {
                left_items as f64 / (moved as f64 / secs)
            };
            (speed, (!open_ended).then_some(eta.round() as u32))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(done: usize, total: usize, run_items: usize, bytes_run: u64) -> Progress {
        Progress {
            total,
            done,
            forwarded: run_items,
            bytes_done: bytes_run,
            bytes_run,
            ..Progress::default()
        }
    }

    fn once(secs: f64, p: &Progress, bytes_total: u64) -> (u64, Option<u32>) {
        Meter::new().estimate(Duration::from_secs_f64(secs), p, bytes_total, false)
    }

    #[test]
    fn no_speed_before_the_first_item_or_half_a_second() {
        assert_eq!(once(5.0, &progress(0, 10, 0, 0), 1000), (0, None));
        assert_eq!(once(0.1, &progress(1, 10, 1, 100), 1000), (0, None));
    }

    #[test]
    fn the_eta_follows_the_bytes_when_the_plan_has_some() {
        // 100 bytes in 2 s: 50 B/s; 900 bytes left: 18 s.
        assert_eq!(once(2.0, &progress(1, 10, 1, 100), 1000), (50, Some(18)));
    }

    #[test]
    fn the_eta_follows_the_items_for_a_plan_of_text() {
        // 2 items in 4 s: 0.5 items/s; 8 left: 16 s.
        assert_eq!(once(4.0, &progress(2, 10, 2, 0), 0), (0, Some(16)));
    }

    #[test]
    fn the_speed_is_the_last_minute_not_the_whole_run() {
        let mut meter = Meter::new();
        let at = Duration::from_secs;
        // A fast first minute (100 B/s), then a slow one (10 B/s).
        meter.estimate(at(60), &progress(1, 10, 1, 6000), 10_000, false);
        let (speed, eta) = meter.estimate(at(120), &progress(2, 10, 2, 6600), 10_000, false);
        assert_eq!((speed, eta), (10, Some(340)));
    }

    #[test]
    fn an_open_ended_run_tells_no_time_left() {
        let p = progress(1, 10, 1, 100);
        let got = Meter::new().estimate(Duration::from_secs(2), &p, 0, true);
        assert_eq!(got, (50, None));
    }
}
