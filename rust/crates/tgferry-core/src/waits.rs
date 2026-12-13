//! How often Telegram asked to wait lately, shared by the window and the command line. Repeated or long waits warn
//! that the account is at risk; nothing stops because of them. The two limits are judgement: Telegram publishes none.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::AppPaths;

/// This many waits within an hour put the account at risk.
pub const REPEATED: u32 = 3;
/// So does one wait longer than this many seconds.
pub const LONG_SECONDS: u32 = 15 * 60;
const HOUR_MS: i64 = 60 * 60 * 1000;

/// One wait Telegram asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Wait {
    /// When it was asked (Unix ms).
    at_ms: i64,
    seconds: u32,
}

impl Wait {
    /// Still running, or over for less than an hour.
    fn recent(self, now_ms: i64) -> bool {
        let end = self.at_ms.saturating_add(i64::from(self.seconds) * 1000);
        now_ms.saturating_sub(end) < HOUR_MS
    }
}

/// The waits of the last hour, counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Recent {
    /// How many.
    pub count: u32,
    /// Repeated or long enough to warn the user.
    pub at_risk: bool,
}

/// The waits of one account, kept in a file so a restart or the next command still counts them.
#[derive(Debug, Default)]
pub struct WaitLog {
    path: Option<PathBuf>,
    waits: Vec<Wait>,
}

impl WaitLog {
    /// The log kept at [`WaitLog::file`]; an unreadable or absent file is an empty log.
    #[must_use]
    pub fn load(path: PathBuf) -> Self {
        Self {
            waits: read(&path),
            path: Some(path),
        }
    }

    /// Where the log of the real or the demo account is.
    #[must_use]
    pub fn file(paths: &AppPaths, demo: bool) -> PathBuf {
        paths.data.join(if demo {
            "waits-demo.json"
        } else {
            "waits.json"
        })
    }

    /// Telegram asked to wait `seconds`, now: keep it, log it, and count the last hour.
    pub fn record(&mut self, seconds: u32, now_ms: i64) -> Recent {
        // The window and the command line share the file.
        if let Some(path) = &self.path {
            let kept = read(path);
            if !kept.is_empty() {
                self.waits = kept;
            }
        }
        self.waits.retain(|w| w.recent(now_ms));
        self.waits.push(Wait {
            at_ms: now_ms,
            seconds,
        });
        self.save();
        let recent = self.recent(now_ms);
        tracing::warn!(
            seconds,
            waits_last_hour = recent.count,
            account_at_risk = recent.at_risk,
            "Telegram asked to wait"
        );
        recent
    }

    /// The waits of the hour before `now_ms`.
    #[must_use]
    pub fn recent(&self, now_ms: i64) -> Recent {
        let mut count = 0_u32;
        let mut long = false;
        for wait in self.waits.iter().filter(|w| w.recent(now_ms)) {
            count = count.saturating_add(1);
            long |= wait.seconds > LONG_SECONDS;
        }
        Recent {
            count,
            at_risk: long || count >= REPEATED,
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        let written = serde_json::to_vec(&self.waits)
            .map_err(std::io::Error::other)
            .and_then(|bytes| {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(path, bytes)
            });
        if let Err(e) = written {
            tracing::warn!(error = %e, "the list of recent waits could not be saved");
        }
    }
}

fn read(path: &Path) -> Vec<Wait> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_000_000_000;

    #[test]
    fn the_third_wait_within_an_hour_is_a_risk_and_old_ones_drop_out() {
        let mut log = WaitLog::default();
        assert_eq!(
            log.record(5, START),
            Recent {
                count: 1,
                at_risk: false
            }
        );
        assert!(!log.record(5, START + 60_000).at_risk);
        assert_eq!(
            log.record(5, START + 120_000),
            Recent {
                count: 3,
                at_risk: true
            }
        );
        assert_eq!(log.recent(START + 2 * HOUR_MS), Recent::default());
    }

    #[test]
    fn one_wait_over_fifteen_minutes_is_a_risk_while_it_runs_and_an_hour_after() {
        assert!(!WaitLog::default().record(LONG_SECONDS, START).at_risk);
        let mut log = WaitLog::default();
        assert!(log.record(7200, START).at_risk);
        assert!(log.recent(START + 2 * HOUR_MS).at_risk);
        assert!(!log.recent(START + 3 * HOUR_MS).at_risk);
    }

    #[test]
    fn the_count_survives_a_restart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("waits.json");
        WaitLog::load(path.clone()).record(5, START);
        assert_eq!(WaitLog::load(path.clone()).record(5, START).count, 2);
        assert_eq!(WaitLog::load(path).recent(START).count, 2);
    }
}
