//! The session file of the logged-in account: created private, and removed with its SQLite side files on logout.
//!
//! The file holds the account's authorization key: anyone who copies it is logged in as the owner. It lives in the data
//! folder, which is private to the user (`0700` on Unix); the file itself is created `0600` before the client opens it,
//! so it is never readable by others, not even for an instant. On Windows the per-user app-data folder inherits an
//! access list for the user only, and the file is created inside it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::paths::private;

/// SQLite side files that can sit next to the database file.
const SIDE_SUFFIXES: [&str; 3] = ["-journal", "-wal", "-shm"];

/// Make sure the session file exists and only its owner can read it: the folder is made private, a missing file is
/// created empty with mode `0600` (an empty file is a valid empty SQLite database), and an existing file is set to
/// `0600`. Call it before the client opens the file.
pub fn prepare(path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
        private(dir)?;
    }
    create_private(path)?;
    private(path)
}

#[cfg(unix)]
fn create_private(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map(drop)
}

#[cfg(not(unix))]
fn create_private(path: &Path) -> io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map(drop)
}

/// Whether no other user can read or write the file (always `true` off Unix, where the folder's access list decides).
#[cfg(unix)]
pub fn is_private(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    Ok(fs::metadata(path)?.permissions().mode().trailing_zeros() >= 6)
}

/// Whether no other user can read or write the file (always `true` off Unix, where the folder's access list decides).
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "same signature as the Unix version, which can fail"
)]
pub fn is_private(_path: &Path) -> io::Result<bool> {
    Ok(true)
}

/// Every file that makes up the session: the database and its SQLite side files.
#[must_use]
pub fn files(path: &Path) -> Vec<PathBuf> {
    let mut all = vec![path.to_path_buf()];
    for suffix in SIDE_SUFFIXES {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        all.push(PathBuf::from(name));
    }
    all
}

/// Delete the session file and its side files. `true` when something was removed; a missing file is not an error.
pub fn forget(path: &Path) -> io::Result<bool> {
    let mut removed = false;
    for file in files(path) {
        match fs::remove_file(&file) {
            Ok(()) => removed = true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(root: &Path) -> PathBuf {
        root.join("data").join("sessions").join("account.session")
    }

    #[test]
    fn a_new_session_file_is_private_in_a_private_folder() {
        let root = tempfile::tempdir().expect("tempdir");
        let path = session(root.path());
        prepare(&path).expect("prepare");
        assert!(path.is_file());
        assert!(is_private(&path).expect("mode"));
        assert!(is_private(path.parent().expect("dir")).expect("mode"));
    }

    #[cfg(unix)]
    #[test]
    fn a_world_readable_file_is_tightened_and_its_content_kept() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().expect("tempdir");
        let path = session(root.path());
        fs::create_dir_all(path.parent().expect("dir")).expect("dir");
        fs::write(&path, b"keep me").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
        assert!(!is_private(&path).expect("mode"));
        prepare(&path).expect("prepare");
        assert!(is_private(&path).expect("mode"));
        assert_eq!(fs::read(&path).expect("read"), b"keep me");
    }

    #[test]
    fn forget_removes_the_file_and_its_side_files_and_is_idempotent() {
        let root = tempfile::tempdir().expect("tempdir");
        let path = session(root.path());
        prepare(&path).expect("prepare");
        for side in files(&path).into_iter().skip(1) {
            fs::write(side, b"x").expect("side file");
        }
        assert!(forget(&path).expect("forget"));
        assert!(files(&path).iter().all(|f| !f.exists()));
        assert!(!forget(&path).expect("again"));
    }

    #[test]
    fn side_files_are_named_next_to_the_database() {
        let names: Vec<String> = files(Path::new("/d/account.session"))
            .iter()
            .map(|f| f.display().to_string())
            .collect();
        assert_eq!(
            names,
            [
                "/d/account.session",
                "/d/account.session-journal",
                "/d/account.session-wal",
                "/d/account.session-shm"
            ]
        );
    }
}
