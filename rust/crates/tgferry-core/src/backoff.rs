//! Retry with backoff: obey `FLOOD_WAIT`, back off exponentially on temporary failures, give up on the rest.

use std::time::Duration;

use crate::traits::{CallResult, TransferError};

/// The longest wait sat out by itself; a longer one is shown and left to the user.
pub const LONGEST_WAIT: Duration = Duration::from_hours(24);

/// Why [`retry`] is about to wait before calling again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryReason {
    /// Telegram asked for this many seconds (`FLOOD_WAIT`).
    FloodWait {
        /// Seconds asked for.
        seconds: u32,
    },
    /// A temporary failure (network, timeout); the wait doubles each time.
    Temporary,
}

/// One wait of [`retry`], told to the [`Sleeper`] before it sleeps (the app shows it to the user).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryNotice {
    /// Why it waits.
    pub reason: RetryReason,
    /// The attempt that failed (1 for the first call).
    pub attempt: u32,
    /// Calls allowed in total.
    pub max_attempts: u32,
    /// How long it waits now.
    pub wait: Duration,
}

/// Waits. The real one sleeps; tests record the durations.
pub trait Sleeper {
    /// Wait for `duration`.
    fn sleep(&mut self, duration: Duration);

    /// [`retry`] is about to wait for `notice.wait` and call again. Nothing by default.
    fn retrying(&mut self, notice: &RetryNotice) {
        let _ = notice;
    }

    /// Telegram asked to wait: every `FLOOD_WAIT` [`retry`] meets, waited out or not. Nothing by default.
    fn flooded(&mut self, seconds: u32) {
        let _ = seconds;
    }

    /// The user stopped the run while it was waiting: [`retry`] gives up instead of calling again, so a wait that was
    /// cut short never turns into an early request. Never by default.
    fn cancelled(&self) -> bool {
        false
    }
}

/// Sleeps the thread.
#[derive(Debug, Default, Clone, Copy)]
pub struct ThreadSleeper;

impl Sleeper for ThreadSleeper {
    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// How long and how often to retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// Calls in total (the first one included) when the failures are temporary ones.
    pub max_attempts: u32,
    /// Calls in total when Telegram keeps asking to wait.
    pub max_flood_attempts: u32,
    /// Added to every `FLOOD_WAIT` (Telegram's number is a minimum).
    pub flood_margin: Duration,
    /// A `FLOOD_WAIT` longer than this is not waited out: the transfer pauses and can be resumed later.
    pub max_flood_wait: Duration,
    /// First wait after a temporary failure; doubles each time.
    pub base: Duration,
    /// Upper bound of the doubling.
    pub cap: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            max_attempts: 6,
            max_flood_attempts: 6,
            flood_margin: Duration::from_secs(1),
            max_flood_wait: Duration::from_mins(15),
            base: Duration::from_secs(2),
            cap: Duration::from_secs(60),
        }
    }
}

impl Policy {
    /// The wait after the `n`-th temporary failure (`n` starts at 0).
    #[must_use]
    pub fn backoff(&self, n: u32) -> Duration {
        self.base
            .saturating_mul(2_u32.saturating_pow(n))
            .min(self.cap)
    }
}

/// Run `op`, retrying per `policy`. A `FLOOD_WAIT` above `max_flood_wait` is returned as it is.
pub fn retry<T>(
    policy: &Policy,
    sleeper: &mut dyn Sleeper,
    mut op: impl FnMut() -> CallResult<T>,
) -> CallResult<T> {
    let (mut failures, mut floods) = (0_u32, 0_u32);
    loop {
        let err = match op() {
            Ok(v) => return Ok(v),
            Err(e) => e,
        };
        let (reason, wait, attempt, max_attempts) = match err {
            TransferError::FloodWait { seconds } => {
                sleeper.flooded(seconds);
                floods = floods.saturating_add(1);
                let wait = Duration::from_secs(u64::from(seconds));
                if floods >= policy.max_flood_attempts || wait > policy.max_flood_wait {
                    return Err(TransferError::FloodWait { seconds });
                }
                (
                    RetryReason::FloodWait { seconds },
                    wait + policy.flood_margin,
                    floods,
                    policy.max_flood_attempts,
                )
            }
            TransferError::Transient(ref why) => {
                failures += 1;
                if failures >= policy.max_attempts {
                    return Err(err);
                }
                tracing::warn!(attempt = failures, error = %why, "temporary failure, retrying");
                (
                    RetryReason::Temporary,
                    policy.backoff(failures - 1),
                    failures,
                    policy.max_attempts,
                )
            }
            other => return Err(other),
        };
        if let RetryReason::FloodWait { seconds } = reason {
            tracing::warn!(attempt, seconds, "FLOOD_WAIT, waiting before the next call");
        }
        sleeper.retrying(&RetryNotice {
            reason,
            attempt,
            max_attempts,
            wait,
        });
        sleeper.sleep(wait);
        // Stopped during the wait: no further call. A flood wait is still ahead; after a temporary failure the run
        // just ends as stopped.
        if sleeper.cancelled() {
            return Err(match reason {
                RetryReason::FloodWait { seconds } => TransferError::FloodWait { seconds },
                RetryReason::Temporary => TransferError::Cancelled,
            });
        }
    }
}

/// Records the waits instead of sleeping; for tests and dry runs.
#[derive(Debug, Default, Clone)]
pub struct RecordingSleeper {
    /// Every wait asked for, in order.
    pub waits: Vec<Duration>,
    /// Every retry notice, in order.
    pub notices: Vec<RetryNotice>,
}

impl Sleeper for RecordingSleeper {
    fn sleep(&mut self, duration: Duration) {
        self.waits.push(duration);
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        self.notices.push(*notice);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failing(errors: Vec<TransferError>) -> impl FnMut() -> CallResult<u32> {
        let mut queue = errors.into_iter();
        move || queue.next().map_or(Ok(7), Err)
    }

    #[test]
    fn flood_wait_sleeps_the_asked_time_plus_margin_then_succeeds() {
        let mut s = RecordingSleeper::default();
        let r = retry(
            &Policy::default(),
            &mut s,
            failing(vec![TransferError::FloodWait { seconds: 30 }]),
        );
        assert_eq!(r, Ok(7));
        assert_eq!(s.waits, vec![Duration::from_secs(31)]);
    }

    #[test]
    fn temporary_failures_double_the_wait_up_to_the_cap() {
        let mut s = RecordingSleeper::default();
        let policy = Policy {
            max_attempts: 8,
            ..Policy::default()
        };
        let errs = (0..6)
            .map(|_| TransferError::Transient("x".into()))
            .collect();
        assert_eq!(retry(&policy, &mut s, failing(errs)), Ok(7));
        let secs: Vec<u64> = s.waits.iter().map(Duration::as_secs).collect();
        assert_eq!(secs, vec![2, 4, 8, 16, 32, 60]);
    }

    #[test]
    fn every_wait_is_told_before_it_is_slept() {
        let mut s = RecordingSleeper::default();
        let r = retry(
            &Policy::default(),
            &mut s,
            failing(vec![
                TransferError::FloodWait { seconds: 30 },
                TransferError::Transient("net".into()),
            ]),
        );
        assert_eq!(r, Ok(7));
        assert_eq!(
            s.notices,
            vec![
                RetryNotice {
                    reason: RetryReason::FloodWait { seconds: 30 },
                    attempt: 1,
                    max_attempts: 6,
                    wait: Duration::from_secs(31),
                },
                RetryNotice {
                    reason: RetryReason::Temporary,
                    // Waits Telegram asked for and temporary failures are counted apart.
                    attempt: 1,
                    max_attempts: 6,
                    wait: Duration::from_secs(2),
                },
            ]
        );
    }

    #[test]
    fn a_wait_that_is_not_slept_is_not_told() {
        let mut s = RecordingSleeper::default();
        let r = retry(
            &Policy::default(),
            &mut s,
            failing(vec![TransferError::FloodWait { seconds: 7200 }]),
        );
        assert_eq!(r, Err(TransferError::FloodWait { seconds: 7200 }));
        assert_eq!(s.notices, []);
    }

    #[test]
    fn gives_up_after_max_attempts() {
        let mut s = RecordingSleeper::default();
        let policy = Policy {
            max_attempts: 3,
            ..Policy::default()
        };
        let errs = (0..5)
            .map(|_| TransferError::Transient("net".into()))
            .collect();
        let r = retry(&policy, &mut s, failing(errs));
        assert_eq!(r, Err(TransferError::Transient("net".into())));
        assert_eq!(s.waits.len(), 2);
    }

    #[test]
    fn a_stop_during_a_temporary_wait_ends_without_another_call() {
        struct Stopped;
        impl Sleeper for Stopped {
            fn sleep(&mut self, _: Duration) {}
            fn cancelled(&self) -> bool {
                true
            }
        }
        let mut calls = 0;
        let r = retry(&Policy::default(), &mut Stopped, || {
            calls += 1;
            Err::<(), _>(TransferError::Transient("net".into()))
        });
        assert_eq!(r, Err(TransferError::Cancelled));
        assert_eq!(calls, 1);
    }

    #[test]
    fn a_very_long_flood_wait_is_returned_not_slept() {
        let mut s = RecordingSleeper::default();
        let r = retry(
            &Policy::default(),
            &mut s,
            failing(vec![TransferError::FloodWait { seconds: 7200 }]),
        );
        assert_eq!(r, Err(TransferError::FloodWait { seconds: 7200 }));
        assert_eq!(s.waits.len(), 0);
    }

    #[test]
    fn restricted_expired_and_fatal_are_not_retried() {
        for e in [
            TransferError::ForwardRestricted,
            TransferError::Expired,
            TransferError::Fatal("banned".into()),
        ] {
            let mut s = RecordingSleeper::default();
            let r = retry(&Policy::default(), &mut s, failing(vec![e.clone()]));
            assert_eq!(r, Err(e));
            assert_eq!(s.waits.len(), 0);
        }
    }
}
