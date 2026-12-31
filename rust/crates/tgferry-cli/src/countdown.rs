//! Telegram's waits on the command line: say how long and how many in the last hour, count the wait down, go on. A
//! retry after a temporary failure is said too.

use std::time::Duration;

use tgferry_core::backoff::{LONGEST_WAIT, Policy, RetryNotice, RetryReason, Sleeper};
use tgferry_core::transfer::Control;
use tgferry_core::waits::WaitLog;

use crate::progress::Screen;

/// The retry rules of a command: any wait up to a day is sat out, however often Telegram asks.
pub fn continuing() -> Policy {
    Policy {
        max_flood_wait: LONGEST_WAIT,
        max_flood_attempts: u32::MAX,
        ..Policy::default()
    }
}

/// How often the line is printed again where it cannot be rewritten in place (a file, a pipe).
const EVERY: u64 = 60;

/// Sleeps with a countdown: a terminal line is rewritten every second.
pub struct Countdown<'a, 's> {
    screen: &'a Screen<'s>,
    log: WaitLog,
    pause: &'a mut dyn FnMut(Duration),
    flood: bool,
    stop: &'a Control,
}

impl<'a, 's> Countdown<'a, 's> {
    pub fn new(screen: &'a Screen<'s>, log: WaitLog, pause: &'a mut dyn FnMut(Duration)) -> Self {
        Self {
            screen,
            log,
            pause,
            flood: false,
            stop: &crate::STOP,
        }
    }

    /// Stop waiting when `stop` is asked for (Ctrl+C); by default the process-wide request of the command line.
    #[cfg(test)]
    #[must_use]
    pub fn with_stop(mut self, stop: &'a Control) -> Self {
        self.stop = stop;
        self
    }

    fn count_down(&mut self, wait: Duration) {
        let mut left = wait;
        while !left.is_zero() {
            if self.stop.stop_requested() {
                self.screen
                    .line(format_args!("stopped while waiting for Telegram"));
                return;
            }
            let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
            if self.screen.live() || left == wait || seconds.is_multiple_of(EVERY) {
                self.screen
                    .tick(format_args!("continuing in {}", clock(seconds)));
            }
            let step = left.min(Duration::from_secs(1));
            (self.pause)(step);
            left = left.saturating_sub(step);
        }
        self.screen
            .line(format_args!("Telegram's wait is over: continuing"));
    }
}

fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl Sleeper for Countdown<'_, '_> {
    fn sleep(&mut self, duration: Duration) {
        if std::mem::take(&mut self.flood) {
            self.count_down(duration);
            return;
        }
        // In short steps, so Ctrl+C ends the wait after a temporary failure too.
        let mut left = duration;
        while !left.is_zero() && !self.stop.stop_requested() {
            let step = left.min(Duration::from_secs(1));
            (self.pause)(step);
            left = left.saturating_sub(step);
        }
    }

    fn cancelled(&self) -> bool {
        self.stop.stop_requested()
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        self.flood = matches!(notice.reason, RetryReason::FloodWait { .. });
        if notice.reason == RetryReason::Temporary {
            self.screen.line(format_args!(
                "temporary failure (attempt {} of {}): trying again in {}",
                notice.attempt,
                notice.max_attempts,
                clock(notice.wait.as_secs())
            ));
        }
    }

    fn flooded(&mut self, seconds: u32) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        let recent = self.log.record(seconds, now_ms);
        self.screen.line(format_args!(
            "Telegram asked to wait {seconds} s (waits in the last hour: {})",
            recent.count
        ));
        if recent.at_risk {
            self.screen.line(format_args!(
                "WARNING: your account is at risk: Telegram's waits are repeated or long. The run goes on; consider stopping it (Ctrl+C) and running it again later."
            ));
        }
    }
}

#[cfg(test)]
#[path = "countdown_test.rs"]
mod tests;
