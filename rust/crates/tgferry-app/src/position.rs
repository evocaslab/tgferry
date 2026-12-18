//! What the app remembers about one source and destination, for the transfer form: the saved position of a
//! page-by-page run and how much is moved already. Reads the state file only, never asks Telegram.

use std::time::UNIX_EPOCH;

use tgferry_core::chunk;
use tgferry_core::resume::{FileStore, ResumeStore};

use super::{App, files, filter_of, limits_of, u32_of};
use crate::dto::{ApiError, PositionKind, PositionRequest, SavedPosition};

impl App {
    /// The saved position for the chosen chats and selection.
    pub fn saved_position(&self, request: &PositionRequest) -> Result<SavedPosition, ApiError> {
        let limits = limits_of(&request.range)?;
        let query = chunk::Query {
            filter: filter_of(&request.kinds),
            since: limits.since,
            until: limits.until,
            text: request
                .search
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
        };
        let path = self
            .inner
            .paths
            .state_file(&self.state_name(request.from, request.to));
        let store = FileStore::new(path);
        let state = store.load().map_err(|e| files(&e))?;
        let cursor = state.cursor.as_ref().filter(|c| c.chat == request.from);
        let kind = match cursor {
            None => PositionKind::None,
            Some(c) if c.query == query.key() => PositionKind::ThisChoice,
            Some(_) => PositionKind::OtherChoice,
        };
        let saved_at_ms = std::fs::metadata(store.path())
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_millis()).ok());
        Ok(SavedPosition {
            kind,
            after: cursor
                .filter(|_| kind == PositionKind::ThisChoice)
                .map(|c| c.after),
            moved: u32_of(
                state
                    .done
                    .iter()
                    .filter(|(chat, _)| *chat == request.from)
                    .count(),
            ),
            saved_at_ms,
        })
    }
}
