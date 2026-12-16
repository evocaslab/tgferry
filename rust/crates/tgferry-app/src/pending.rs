//! A transfer that waits for Telegram or was interrupted, kept on disk so closing the app does not lose it. It holds
//! chat ids, the filters of the request and counters; no message text and nothing secret.

use std::io::{ErrorKind, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::dto::{TransferRequest, TransferStatus};

/// The saved transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    /// What to run again.
    pub request: TransferRequest,
    /// Where it stood, with `resume_at_ms` when it waits.
    pub status: TransferStatus,
    /// Go on without a click (false: the user paused it, or turned that off, or the app was closed mid-run).
    pub auto: bool,
}

/// The format of the file. 0 is the first one, written without a `version` key.
pub const FORMAT: u32 = 1;

/// Why a saved file was not used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    /// Not valid JSON of the expected shape.
    Unreadable,
    /// Written by a newer release.
    Newer(u32),
}

#[derive(Serialize)]
struct Envelope<'a> {
    version: u32,
    #[serde(flatten)]
    pending: &'a Pending,
}

/// Write it (through a temporary file, synced before the rename, so a crash or a power cut leaves the old one or
/// the new one).
pub fn save(path: &Path, pending: &Pending) {
    let written = serde_json::to_vec(&Envelope {
        version: FORMAT,
        pending,
    })
    .map_err(std::io::Error::other)
    .and_then(|bytes| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let part = path.with_extension("part");
        let mut file = std::fs::File::create(&part)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(&part, path)
    });
    if let Err(e) = written {
        tracing::warn!(error = %e, "the waiting transfer could not be saved");
    }
}

/// The saved one: `Ok(None)` when there is none, `Err` when the file is unreadable or newer than this release
/// (the caller keeps it).
///
/// # Errors
///
/// [`Rejected`] when the file exists but cannot be used.
pub fn load_checked(path: &Path) -> Result<Option<Pending>, Rejected> {
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(None);
    };
    let unreadable = |e: &serde_json::Error| {
        tracing::warn!(error = %e, "the saved waiting transfer is unreadable");
        Rejected::Unreadable
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| unreadable(&e))?;
    let version = value
        .get("version")
        .map_or(Some(0), serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or(Rejected::Unreadable)?;
    if version > FORMAT {
        return Err(Rejected::Newer(version));
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(|e| unreadable(&e))
}

/// The saved one, if there is a usable one.
#[must_use]
pub fn load(path: &Path) -> Option<Pending> {
    load_checked(path).ok().flatten()
}

/// Move a rejected file aside (`<file>.rejected`) so it is kept and no run overwrites or removes it.
pub fn set_aside(path: &Path) {
    let mut target = path.with_extension("rejected");
    let mut n = 1;
    while target.exists() {
        target = path.with_extension(format!("rejected{n}"));
        n += 1;
    }
    if let Err(e) = std::fs::rename(path, &target) {
        tracing::warn!(error = %e, "the rejected waiting transfer could not be set aside");
    }
}

/// Forget it.
pub fn remove(path: &Path) {
    if let Err(e) = std::fs::remove_file(path)
        && e.kind() != ErrorKind::NotFound
    {
        tracing::warn!(error = %e, "the saved waiting transfer could not be removed");
    }
}
