//! Replacing a kept file whole: a crash or a power cut leaves the old content or the new one, never a torn file.

use std::io;
use std::path::Path;

/// Replace `path` with `bytes` (`keel::fs::atomic_write`, synced), creating its folders; the file gets the default
/// permissions. A secret goes through `atomic_write` with `Mode::private` instead.
///
/// # Errors
///
/// Any I/O error from creating the folder, writing, syncing or renaming; `path` is then unchanged.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    keel::fs::atomic_write(
        path,
        bytes,
        keel::fs::Mode {
            file: None,
            dir: None,
            fsync: true,
        },
    )
}
