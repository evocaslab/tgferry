//! `config.yaml` (settings) and `credentials.yaml` (the `api_id` and `api_hash` from my.telegram.org).
//!
//! A missing file is normal (defaults, nothing written). A broken file is an error that names the file. The
//! credentials file is private to the user and lives in the config folder, never in the repository.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::private;

/// A config file could not be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Disk error.
    #[error("{path}: {source}")]
    Io {
        /// File.
        path: PathBuf,
        /// Cause.
        source: std::io::Error,
    },
    /// Invalid YAML or an unknown key (the message has the line).
    #[error("{path}: {message}")]
    Yaml {
        /// File.
        path: PathBuf,
        /// The parser's or the writer's message.
        message: String,
    },
}

/// Settings the user may edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    /// UI language: `ua` or `en`.
    pub language: String,
    /// A `FLOOD_WAIT` longer than this many seconds pauses the transfer instead of being waited out.
    pub max_flood_wait_seconds: u64,
    /// Save the resume state every this many items.
    pub save_every: usize,
    /// Keep the session file after the app closes, so the next start is logged in. When off, the session file is
    /// deleted at the next start (the account then logs in again with a code).
    pub stay_logged_in: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "ua".to_owned(),
            max_flood_wait_seconds: 900,
            save_every: 25,
            stay_logged_in: true,
        }
    }
}

/// The Telegram application keys. The hash is a secret: it is never logged or printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    /// Numeric app id.
    pub api_id: i32,
    /// App hash.
    pub api_hash: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("api_id", &self.api_id)
            .field("api_hash", &"<hidden>")
            .finish()
    }
}

fn read<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Option<T>, ConfigError> {
    match fs::read_to_string(path) {
        Ok(text) => serde_saphyr::from_str(&text)
            .map(Some)
            .map_err(|e| ConfigError::Yaml {
                path: path.to_path_buf(),
                message: e.to_string(),
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ConfigError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Load `config.yaml`; defaults when it does not exist.
pub fn load_config(path: &Path) -> Result<Config, ConfigError> {
    Ok(read(path)?.unwrap_or_default())
}

/// Save `config.yaml` (only when the user saves).
pub fn save_config(path: &Path, config: &Config) -> Result<(), ConfigError> {
    write(path, config, crate::files::replace)
}

/// Load `credentials.yaml`; `None` when the user has not entered them yet.
pub fn load_credentials(path: &Path) -> Result<Option<Credentials>, ConfigError> {
    read(path)
}

/// Save `credentials.yaml`, readable by the owner only.
pub fn save_credentials(path: &Path, credentials: &Credentials) -> Result<(), ConfigError> {
    // Create the file private first, so the secret is never in a file other users can read, not even briefly.
    crate::session_store::prepare(path).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    // The file that replaces it is created private too.
    write(path, credentials, |path, bytes| {
        keel::fs::atomic_write(path, bytes, keel::fs::Mode::private())
    })?;
    private(path).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn write<T: Serialize>(
    path: &Path,
    value: &T,
    replace: fn(&Path, &[u8]) -> std::io::Result<()>,
) -> Result<(), ConfigError> {
    let text = serde_saphyr::to_string(value).map_err(|e| ConfigError::Yaml {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    replace(path, text.as_bytes()).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_config_is_the_defaults_and_writes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.yaml");
        assert_eq!(load_config(&path).expect("load"), Config::default());
        assert!(!path.exists());
        assert!(
            load_credentials(&dir.path().join("c.yaml"))
                .expect("load")
                .is_none()
        );
    }

    #[test]
    fn an_unknown_key_is_an_error_naming_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.yaml");
        fs::write(&path, "languge: en\n").expect("write");
        let err = load_config(&path).expect_err("unknown key");
        let text = err.to_string();
        assert!(
            text.contains("config.yaml") && text.contains("languge"),
            "{text}"
        );
    }

    #[test]
    fn credentials_round_trip_are_private_and_hidden_in_debug() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("credentials.yaml");
        let c = Credentials {
            api_id: 12345,
            api_hash: "abababababababab".to_owned(),
        };
        save_credentials(&path, &c).expect("save");
        assert_eq!(load_credentials(&path).expect("load"), Some(c.clone()));
        assert!(!format!("{c:?}").contains("abababababababab"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
    }
}
