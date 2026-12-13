//! Telegram's waits on the command line: say how long and how many in the last hour, count the wait down, go on.

use std::io::Write;
use std::time::Duration;

use tgferry_core::backoff::{LONGEST_WAIT, Policy, RetryNotice, RetryReason, Sleeper};
use tgferry_core::waits::WaitLog;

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

/// Sleeps with a countdown. `live`: the output is a terminal, so one line is rewritten every second.
pub struct Countdown<'a> {
    out: &'a mut dyn Write,
    live: bool,
    log: WaitLog,
    pause: &'a mut dyn FnMut(Duration),
    flood: bool,
}

impl<'a> Countdown<'a> {
    pub fn new(
        out: &'a mut dyn Write,
        live: bool,
        log: WaitLog,
        pause: &'a mut dyn FnMut(Duration),
    ) -> Self {
        Self {
            out,
            live,
            log,
            pause,
            flood: false,
        }
    }

    /// A lost progress line must not end a transfer.
    fn say(&mut self, text: std::fmt::Arguments<'_>) {
        if let Err(e) = self.out.write_fmt(text).and_then(|()| self.out.flush()) {
            tracing::debug!(error = %e, "the countdown could not be written");
        }
    }

    fn count_down(&mut self, wait: Duration) {
        let mut left = wait;
        while !left.is_zero() {
            let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
            if self.live {
                self.say(format_args!("\rcontinuing in {}   ", clock(seconds)));
            } else if left == wait || seconds.is_multiple_of(EVERY) {
                self.say(format_args!("continuing in {}\n", clock(seconds)));
            }
            let step = left.min(Duration::from_secs(1));
            (self.pause)(step);
            left = left.saturating_sub(step);
        }
        let start = if self.live { "\r" } else { "" };
        self.say(format_args!("{start}Telegram's wait is over: continuing\n"));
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

impl Sleeper for Countdown<'_> {
    fn sleep(&mut self, duration: Duration) {
        if std::mem::take(&mut self.flood) {
            self.count_down(duration);
        } else {
            (self.pause)(duration);
        }
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        self.flood = matches!(notice.reason, RetryReason::FloodWait { .. });
    }

    fn flooded(&mut self, seconds: u32) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        let recent = self.log.record(seconds, now_ms);
        self.say(format_args!(
            "Telegram asked to wait {seconds} s (waits in the last hour: {})\n",
            recent.count
        ));
        if recent.at_risk {
            self.say(format_args!(
                "WARNING: your account is at risk: Telegram's waits are repeated or long. The transfer goes on; consider stopping it (Ctrl+C) and running it again later.\n"
            ));
        }
    }
}

#[cfg(test)]
#[path = "countdown_test.rs"]
mod tests;
