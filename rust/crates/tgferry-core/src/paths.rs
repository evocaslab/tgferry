//! The folders of the app, per OS (HQ practices/desktop-app-folders-config-logs.md). Every path comes from here.
//!
//! Config holds what the user edits (`config.yaml`, `credentials.yaml`); data holds sessions and transfer state;
//! logs and cache are their own folders. `TGFERRY_HOME` puts all four under one folder (tests, portable runs).

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::Serialize;

/// The product slug: the folder name everywhere.
pub const APP_SLUG: &str = "tgferry";
/// The slug before the rename to tgferry (0.2.x): its folders are moved to the new ones once.
pub const LEGACY_SLUG: &str = "tg-media-move";
/// Environment variable that moves every folder under one root.
pub const HOME_VAR: &str = "TGFERRY_HOME";

/// The four folders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppPaths {
    /// User-edited settings and the api credentials.
    pub config: PathBuf,
    /// Sessions and transfer state: the user's work, never deleted by a cleaner.
    pub data: PathBuf,
    /// Daily log files.
    pub logs: PathBuf,
    /// Rebuildable files.
    pub cache: PathBuf,
}

impl AppPaths {
    /// The OS folders, or the sub-folders of `TGFERRY_HOME` when it is set. `None` when the OS has no home.
    ///
    /// On the OS folders, a folder left by the old name (`tg-media-move`) is moved to the new one first, when the new
    /// one does not exist yet, so a saved session and the transfer state survive the rename.
    #[must_use]
    pub fn resolve() -> Option<Self> {
        if let Some(root) = std::env::var_os(HOME_VAR) {
            return Some(Self::under(Path::new(&root)));
        }
        let paths = Self::os(APP_SLUG)?;
        if let Some(legacy) = Self::os(LEGACY_SLUG)
            && let Err(error) = paths.adopt(&legacy)
        {
            tracing::warn!(%error, "could not move the folders of the old name");
        }
        Some(paths)
    }

    /// The OS folders for `slug`.
    fn os(slug: &str) -> Option<Self> {
        let dirs = ProjectDirs::from("dev", "evocaslab", slug)?;
        let logs = dirs
            .state_dir()
            .map_or_else(|| dirs.data_local_dir().join("logs"), |s| s.join("logs"));
        Some(Self {
            config: dirs.config_dir().to_path_buf(),
            data: dirs.data_dir().to_path_buf(),
            logs,
            cache: dirs.cache_dir().to_path_buf(),
        })
    }

    /// Move each of `legacy`'s folders to this one's place when it exists and this one does not yet.
    pub fn adopt(&self, legacy: &Self) -> std::io::Result<()> {
        let pairs = [
            (&legacy.config, &self.config),
            (&legacy.data, &self.data),
            (&legacy.logs, &self.logs),
            (&legacy.cache, &self.cache),
        ];
        for (old, new) in pairs {
            if old != new && old.is_dir() && !new.exists() {
                if let Some(parent) = new.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::rename(old, new)?;
            }
        }
        Ok(())
    }

    /// All four folders under `root`.
    #[must_use]
    pub fn under(root: &Path) -> Self {
        Self {
            config: root.join("config"),
            data: root.join("data"),
            logs: root.join("logs"),
            cache: root.join("cache"),
        }
    }

    /// `config.yaml`.
    #[must_use]
    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.yaml")
    }

    /// `credentials.yaml`: `api_id` and `api_hash`.
    #[must_use]
    pub fn credentials_file(&self) -> PathBuf {
        self.config.join("credentials.yaml")
    }

    /// The session file of the one logged-in account.
    #[must_use]
    pub fn session_file(&self) -> PathBuf {
        self.data.join("sessions").join("account.session")
    }

    /// The resume state of one transfer.
    #[must_use]
    pub fn state_file(&self, name: &str) -> PathBuf {
        self.data.join("transfers").join(format!("{name}.json"))
    }

    /// Create the folders (private to the user on Unix, they hold sessions).
    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [&self.config, &self.data, &self.logs, &self.cache] {
            fs::create_dir_all(dir)?;
            private(dir)?;
        }
        Ok(())
    }
}

/// Make `path` readable by the owner only (no-op off Unix).
#[cfg(unix)]
pub fn private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if path.is_dir() { 0o700 } else { 0o600 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

/// Make `path` readable by the owner only (no-op off Unix).
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "same signature as the Unix version, which can fail"
)]
pub fn private(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_distinct_folders_under_the_root() {
        let p = AppPaths::under(Path::new("/x"));
        let all = [&p.config, &p.data, &p.logs, &p.cache];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert!(p.session_file().ends_with("sessions/account.session"));
        assert!(p.credentials_file().ends_with("config/credentials.yaml"));
    }

    #[test]
    fn ensure_creates_private_folders_and_nothing_else() {
        let root = tempfile::tempdir().expect("tempdir");
        let p = AppPaths::under(&root.path().join("app"));
        p.ensure().expect("ensure");
        assert!(p.config.is_dir() && p.data.is_dir() && p.logs.is_dir() && p.cache.is_dir());
        assert!(!p.config_file().exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&p.data).expect("meta").permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
    }

    #[test]
    fn the_old_folders_move_once_and_never_over_new_ones() {
        let root = tempfile::tempdir().expect("tempdir");
        let old = AppPaths::under(&root.path().join(LEGACY_SLUG));
        let new = AppPaths::under(&root.path().join(APP_SLUG));
        fs::create_dir_all(old.session_file().parent().expect("parent")).expect("old data");
        fs::write(old.session_file(), "s").expect("session");
        fs::create_dir_all(&old.config).expect("old config");
        fs::create_dir_all(&new.config).expect("new config");
        new.adopt(&old).expect("adopt");
        assert_eq!(fs::read_to_string(new.session_file()).expect("moved"), "s");
        assert!(!old.data.exists());
        assert!(
            old.config.is_dir(),
            "an existing new folder is never replaced"
        );
        new.adopt(&old).expect("second run is a no-op");
    }

    #[test]
    fn the_slug_is_lowercase_hyphen_ascii() {
        assert!(APP_SLUG.chars().all(|c| c.is_ascii_lowercase() || c == '-'));
    }
}
