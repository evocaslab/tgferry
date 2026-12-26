//! Resume state: what is already copied, so a stop (or a crash) loses nothing, and the key of the send ids, so a
//! message sent again after a lost answer (or a crash before the save) carries the id Telegram has already seen.

use std::collections::BTreeSet;
use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dedupe::Dedupe;
use crate::model::{ChatId, MessageId};
use crate::traits::SendId;

/// The reason of a message whose album arrived only in part: no later run sends it again by itself.
pub const PARTIAL: &str = "partial";

/// A fresh key for [`send_id`], random per transfer: a new transfer of the same messages is a new send.
#[must_use]
pub fn new_send_key() -> u64 {
    // The standard library seeds this hasher from the system's randomness.
    RandomState::new().build_hasher().finish()
}

/// The id message `message` of `chat` is sent with in the transfer that holds `key`: the same one in every retry and
/// every resumed run. The mixing is `SplitMix64`, written out because the ids must not change with a release.
#[must_use]
pub const fn send_id(key: u64, chat: ChatId, message: MessageId) -> SendId {
    const fn mix(value: u64) -> u64 {
        let mut z = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    let in_chat = mix(key ^ chat.cast_unsigned());
    // One mix is a bijection, so two messages of a chat never share an id.
    mix(in_chat ^ message.cast_unsigned() as u64).cast_signed()
}

/// One item that could not be copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// Chat of the message.
    pub chat: ChatId,
    /// Message id.
    pub message: MessageId,
    /// Short machine reason (`expired`, `transient`, `unsupported`, [`PARTIAL`]).
    pub reason: String,
}

/// The format of the state file. 0 is the first one, written without a `version` key.
pub const FORMAT: u32 = 1;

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
    /// The key of this transfer's send ids ([`send_id`]), made by the first run; older state files have none.
    #[serde(default)]
    pub send_key: Option<u64>,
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
    /// The file was written by a newer release; it is kept untouched.
    #[error("{path}: written by a newer release (format {version}, this one reads up to {FORMAT})")]
    Newer {
        /// File involved.
        path: PathBuf,
        /// Its format.
        version: u32,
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
            Ok(text) => {
                let parse = |source| StoreError::Parse {
                    path: self.path.clone(),
                    source,
                };
                let value: serde_json::Value = serde_json::from_str(&text).map_err(parse)?;
                let version = value
                    .get("version")
                    .and_then(serde_json::Value::as_u64)
                    .map_or(0, |v| u32::try_from(v).unwrap_or(u32::MAX));
                if version > FORMAT {
                    return Err(StoreError::Newer {
                        path: self.path.clone(),
                        version,
                    });
                }
                serde_json::from_value(value).map_err(parse)
            }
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
        let parse = |source| StoreError::Parse {
            path: self.path.clone(),
            source,
        };
        let mut value = serde_json::to_value(state).map_err(parse)?;
        if let Some(map) = value.as_object_mut() {
            map.insert("version".into(), FORMAT.into());
        }
        let text = serde_json::to_string(&value).map_err(parse)?;
        let mut file = fs::File::create(&tmp).map_err(io)?;
        file.write_all(text.as_bytes()).map_err(io)?;
        file.sync_all().map_err(io)?;
        drop(file);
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
    fn send_ids_repeat_for_a_message_and_differ_between_messages_chats_and_transfers() {
        assert_eq!(send_id(7, 1, 10), send_id(7, 1, 10));
        let mut all = BTreeSet::new();
        for key in [0, 7, u64::MAX] {
            for chat in [-1_001_234_567_890, 1, 2] {
                all.extend((1..=100).map(|message| send_id(key, chat, message)));
            }
        }
        assert_eq!(all.len(), 900);
        assert_ne!(new_send_key(), new_send_key());
    }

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
            // Above what a signed or a floating point number holds exactly.
            send_key: Some(u64::MAX - 1),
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
    fn a_file_of_the_previous_release_has_no_version_and_loads() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("state.json");
        // The previous release wrote the state fields and no `version` key.
        let mut written = State {
            destination: Some(5),
            ..State::default()
        };
        written.done.insert((1, 10));
        let old = serde_json::to_string(&written).expect("json");
        assert!(!old.contains("version"));
        fs::write(&path, old).expect("write");
        let state = FileStore::new(&path).load().expect("load");
        assert_eq!(state.destination, Some(5));
        assert!(state.done.contains(&(1, 10)));
    }

    #[test]
    fn a_saved_file_carries_the_version() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("state.json");
        FileStore::new(&path).save(&State::default()).expect("save");
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.contains(&format!("\"version\":{FORMAT}")), "{text}");
    }

    #[test]
    fn a_newer_file_is_refused_and_left_untouched() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("state.json");
        let newer = format!(r#"{{"version":{},"destination":5}}"#, FORMAT + 1);
        fs::write(&path, &newer).expect("write");
        let err = FileStore::new(&path).load().expect_err("must fail");
        assert!(matches!(err, StoreError::Newer { .. }), "{err}");
        assert_eq!(fs::read_to_string(&path).expect("read"), newer);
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
