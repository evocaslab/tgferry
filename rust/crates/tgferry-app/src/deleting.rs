//! Deleting the moved messages from the source chat. It reads the whole source first, so both the check and the run
//! tell how far they are and can be stopped; a run stopped between two batches leaves the rest where it was.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tgferry_core::backoff::{Policy, RetryNotice, RetryReason, Sleeper};
use tgferry_core::cleanup;
use tgferry_core::model::MessageId;
use tgferry_core::overview;
use tgferry_core::resume::{FileStore, ResumeStore};
use tgferry_core::traits::Account;

use super::{App, Role, files, filter_of, find, lock, telegram, u32_of};
use crate::activity;
use crate::dto::{
    ActivityKind, ApiError, DeleteInfo, DeleteRequest, DeleteResult, DeleteStatus, ErrorCode,
    TransferRequest, TransferState,
};

/// How often a retry wait looks for "stop".
const TICK: Duration = Duration::from_millis(100);
/// The longest Telegram wait sat out while the user looks at the screen; a longer one is an error.
const SHORT: Duration = Duration::from_mins(1);

/// No check or deletion under way.
pub(super) const fn none() -> DeleteStatus {
    DeleteStatus {
        reading: None,
        total: 0,
        deleted: 0,
        resume_at_ms: None,
    }
}

/// Waits between two tries of a page, in small steps so "stop" is seen, and puts each retry in the activity.
struct Stoppable<'a> {
    app: &'a App,
    stop: &'a AtomicBool,
}

impl Stoppable<'_> {
    /// Show (or clear) when a flood wait ends, next to the count read so far.
    fn waits_until(&self, resume_at_ms: Option<i64>) {
        if let Ok(mut status) = self.app.inner.deletion.lock() {
            status.resume_at_ms = resume_at_ms;
        }
    }
}

impl Sleeper for Stoppable<'_> {
    fn sleep(&mut self, duration: Duration) {
        let started = Instant::now();
        while started.elapsed() < duration && !self.cancelled() {
            std::thread::sleep(TICK.min(duration.saturating_sub(started.elapsed())));
        }
        self.waits_until(None);
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        if matches!(notice.reason, RetryReason::FloodWait { .. }) {
            let wait = i64::try_from(notice.wait.as_millis()).unwrap_or(i64::MAX);
            self.waits_until(Some(activity::now_ms().saturating_add(wait)));
        }
        if let Ok(mut log) = self.app.inner.activity.lock() {
            log.single(activity::retry_note(notice), activity::now_ms());
        }
    }

    fn flooded(&mut self, seconds: u32) {
        self.app
            .flood_seen(None, crate::dto::ActivityKind::Transfer, seconds);
    }

    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

fn stopped() -> ApiError {
    ApiError::new(ErrorCode::Stopped, "stopped by the user")
}

impl App {
    /// How far the delete check or the deletion is. Never waits for Telegram.
    pub fn delete_status(&self) -> Result<DeleteStatus, ApiError> {
        Ok(*lock(&self.inner.deletion)?)
    }

    /// Stop the delete check, or the deletion after the batch in flight.
    pub fn delete_cancel(&self) -> Result<DeleteStatus, ApiError> {
        self.inner.delete_stop.store(true, Ordering::SeqCst);
        self.delete_status()
    }

    fn deletion_at(&self, status: DeleteStatus) {
        if let Ok(mut slot) = self.inner.deletion.lock() {
            *slot = status;
        }
    }

    /// The messages the last finished transfer moved that are still in the source chat, and the request behind them.
    fn deletable(
        &self,
        account: &mut dyn Account,
    ) -> Result<(TransferRequest, String, Vec<MessageId>), ApiError> {
        let request = {
            let slot = lock(&self.inner.transfer)?;
            if slot.status.state != TransferState::Finished {
                return Err(ApiError::new(
                    ErrorCode::NotFinished,
                    "deleting needs a finished transfer",
                ));
            }
            slot.request.clone().ok_or_else(|| {
                ApiError::new(ErrorCode::NotFinished, "deleting needs a finished transfer")
            })?
        };
        let found = find(account, &self.inner.search, request.from, Role::Source);
        let chat = self.counted_flood(None, ActivityKind::Delete, found)?;
        let policy = Policy {
            max_flood_wait: SHORT,
            ..Policy::default()
        };
        let mut sleeper = Stoppable {
            app: self,
            stop: &self.inner.delete_stop,
        };
        let history = overview::read_all(account, chat.id, &policy, &mut sleeper, &mut |read| {
            self.deletion_at(DeleteStatus {
                reading: Some(u32_of(read)),
                ..none()
            });
            !self.inner.delete_stop.load(Ordering::SeqCst)
        })
        .map_err(|e| telegram(&e))?
        .ok_or_else(stopped)?;
        let state = FileStore::new(
            self.inner
                .paths
                .state_file(&self.state_name(request.from, request.to)),
        )
        .load()
        .map_err(|e| files(&e))?;
        let ids = cleanup::deletable(chat.id, &history, &filter_of(&request.kinds), &state);
        Ok((request, chat.title, ids))
    }

    /// Run a check or a deletion with a fresh "stop" and an empty status before and after.
    fn deleting<R>(
        &self,
        f: impl FnOnce(&mut dyn Account) -> Result<R, ApiError>,
    ) -> Result<R, ApiError> {
        self.with_account(|a| {
            self.inner.delete_stop.store(false, Ordering::SeqCst);
            let result = f(a);
            self.deletion_at(none());
            result
        })
    }

    /// How many moved messages deleting would remove from the source chat. Changes nothing.
    pub fn delete_preview(&self) -> Result<DeleteInfo, ApiError> {
        self.deleting(|a| {
            let (_, title, ids) = self.deletable(a)?;
            Ok(DeleteInfo {
                title,
                count: u32_of(ids.len()),
            })
        })
    }

    /// Delete the moved messages from the source chat for good. The caller passes the count it showed: when the number
    /// is not the same now, nothing is deleted.
    pub fn delete_run(&self, input: &DeleteRequest) -> Result<DeleteResult, ApiError> {
        self.deleting(|a| {
            let (request, _, ids) = self.deletable(a)?;
            if u32_of(ids.len()) != input.confirm_count {
                return Err(ApiError::new(
                    ErrorCode::ConfirmMismatch,
                    format!(
                        "{} messages would be deleted, not {}",
                        ids.len(),
                        input.confirm_count
                    ),
                ));
            }
            let total = u32_of(ids.len());
            let report = cleanup::delete_moved_while(a, request.from, &ids, &mut |deleted| {
                self.deletion_at(DeleteStatus {
                    total,
                    deleted: u32_of(deleted),
                    ..none()
                });
                !self.inner.delete_stop.load(Ordering::SeqCst)
            });
            lock(&self.inner.search)?.refresh();
            lock(&self.inner.histories)?.forget(request.from);
            tracing::info!(
                requested = report.requested,
                deleted = report.deleted,
                "moved messages deleted from the source chat"
            );
            Ok(DeleteResult {
                requested: u32_of(report.requested),
                deleted: u32_of(report.deleted),
                failed: u32_of(report.failed()),
                message: report.error,
            })
        })
    }
}

#[cfg(test)]
#[path = "deleting_test.rs"]
mod tests;
