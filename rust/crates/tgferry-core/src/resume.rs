//! Resume state: what is already copied, so a stop (or a crash) loses nothing and nothing is sent twice.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dedupe::Dedupe;
use crate::model::{ChatId, MessageId};

/// One item that could not be copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// Chat of the message.
    pub chat: ChatId,
    /// Message id.
    pub message: MessageId,
    /// Short machine reason (`expired`, `transient`, `fatal`).
    pub reason: String,
}

/// The persisted state of one transfer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// Destination chat the items were sent to; a run towards another chat must start a new state.
    pub destination: Option<ChatId>,
    /// Messages already copied.
    pub done: BTreeSet<(ChatId, MessageId)>,
    /// Unique ids already copied (dedupe across runs and chats).
    pub copied: Dedupe,
    /// Items that failed for good.
    pub failed: Vec<Failure>,
    /// Where a chunked copy of a big chat stopped (see [`crate::chunk`]); older state files have none.
    #[serde(default)]
    pub cursor: Option<crate::chunk::Cursor>,
}

/// Where the state lives.
pub trait ResumeStore {
    /// The saved state, or an empty one when nothing was saved.
    fn load(&self) -> Result<State, StoreError>;
    /// Save the state (atomically for files).
    fn save(&mut self, state: &State) -> Result<(), StoreError>;
}

/// The state file could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Disk error, with the file.
    #[error("{path}: {source}")]
    Io {
        /// File involved.
        path: PathBuf,
        /// Cause.
        source: std::io::Error,
    },
    /// The file is not valid state JSON.
    #[error("{path}: {source}")]
    Parse {
        /// File involved.
        path: PathBuf,
        /// Cause.
        source: serde_json::Error,
    },
}

/// A JSON file; written to `<file>.tmp` and renamed, so a crash leaves the old state intact.
#[derive(Debug, Clone)]
pub struct FileStore {
    path: PathBuf,
}

impl FileStore {
    /// A store in `path` (the parent folder is created on save).
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ResumeStore for FileStore {
    fn load(&self) -> Result<State, StoreError> {
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text).map_err(|source| StoreError::Parse {
                path: self.path.clone(),
                source,
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
            Err(source) => Err(StoreError::Io {
                path: self.path.clone(),
                source,
            }),
        }
    }

    fn save(&mut self, state: &State) -> Result<(), StoreError> {
        let io = |source| StoreError::Io {
            path: self.path.clone(),
            source,
        };
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let text = serde_json::to_string(state).map_err(|source| StoreError::Parse {
            path: self.path.clone(),
            source,
        })?;
        fs::write(&tmp, text).map_err(io)?;
        fs::rename(&tmp, &self.path).map_err(io)
    }
}

/// In memory; for tests.
#[derive(Debug, Clone, Default)]
pub struct MemoryStore {
    /// The saved state.
    pub state: State,
    /// How often `save` was called.
    pub saves: usize,
}

impl ResumeStore for MemoryStore {
    fn load(&self) -> Result<State, StoreError> {
        Ok(self.state.clone())
    }

    fn save(&mut self, state: &State) -> Result<(), StoreError> {
        self.state = state.clone();
        self.saves += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_an_empty_state() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FileStore::new(dir.path().join("none.json"));
        assert_eq!(store.load().expect("load"), State::default());
    }

    #[test]
    fn state_survives_a_save_and_load() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = FileStore::new(dir.path().join("sub/state.json"));
        let mut state = State {
            destination: Some(42),
            ..State::default()
        };
        state.done.insert((1, 10));
        state.copied.insert("uid");
        state.failed.push(Failure {
            chat: 1,
            message: 11,
            reason: "expired".into(),
        });
        store.save(&state).expect("save");
        assert_eq!(store.load().expect("load"), state);
        assert!(!dir.path().join("sub/state.json.tmp").exists());
    }

    #[test]
    fn a_broken_file_is_an_error_that_names_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("state.json");
        fs::write(&path, "{not json").expect("write");
        let err = FileStore::new(&path).load().expect_err("must fail");
        assert!(err.to_string().contains("state.json"));
    }
}
