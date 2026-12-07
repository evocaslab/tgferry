//! A transfer that waits for Telegram, kept on disk so closing the app does not lose it. It holds chat ids, the
//! filters of the request and counters; no message text and nothing secret.

use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::dto::{TransferRequest, TransferStatus};

/// The waiting transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    /// What to run again.
    pub request: TransferRequest,
    /// Where it stood, with `resume_at_ms`.
    pub status: TransferStatus,
    /// Go on without a click (false: the user paused it, or turned that off).
    pub auto: bool,
}

/// Write it (through a temporary file, so a crash leaves the old one or the new one).
pub fn save(path: &Path, pending: &Pending) {
    let written = serde_json::to_vec(pending)
        .map_err(std::io::Error::other)
        .and_then(|bytes| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let part = path.with_extension("part");
            std::fs::write(&part, bytes)?;
            std::fs::rename(&part, path)
        });
    if let Err(e) = written {
        tracing::warn!(error = %e, "the waiting transfer could not be saved");
    }
}

/// The saved one, if there is a readable one.
#[must_use]
pub fn load(path: &Path) -> Option<Pending> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|e| tracing::warn!(error = %e, "the saved waiting transfer is unreadable"))
        .ok()
}

/// Forget it.
pub fn remove(path: &Path) {
    if let Err(e) = std::fs::remove_file(path)
        && e.kind() != ErrorKind::NotFound
    {
        tracing::warn!(error = %e, "the saved waiting transfer could not be removed");
    }
}
