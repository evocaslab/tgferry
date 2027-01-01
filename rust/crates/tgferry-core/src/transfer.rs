//! The transfer loop: walk the plan, forward first, download and send a copy when forwarding is refused, obey
//! `FLOOD_WAIT`, save the resume state, stop on request (also in the middle of one file). This loop never deletes a source message; the optional deletion is the separate step in
//! [`crate::cleanup`].

use std::collections::BTreeSet;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use crate::backoff::{Policy, RetryNotice, RetryReason, Sleeper, retry};
use crate::model::{ChatId, ContentKind, Message, MessageId};
use crate::plan::{CopyPlan, Method, PlanEntry};
use crate::resume::{Failure, PARTIAL, ResumeStore, State, StoreError, new_send_key, send_id};
use crate::traits::{Account, CallResult, FileBytes, TransferError};

/// Writes the state before a flood wait: the wait may be an hour, and an app closed during it must not forget what
/// was already moved.
struct SaveBeforeWait<'a> {
    inner: &'a mut dyn Sleeper,
    store: &'a mut dyn ResumeStore,
    state: &'a State,
    failed: Option<StoreError>,
}

impl Sleeper for SaveBeforeWait<'_> {
    fn sleep(&mut self, duration: std::time::Duration) {
        self.inner.sleep(duration);
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        if matches!(notice.reason, RetryReason::FloodWait { .. })
            && let Err(e) = self.store.save(self.state)
        {
            self.failed = Some(e);
        }
        self.inner.retrying(notice);
    }

    fn cancelled(&self) -> bool {
        self.inner.cancelled()
    }

    fn flooded(&mut self, seconds: u32) {
        self.inner.flooded(seconds);
    }
}

/// A request to stop (pause): the file in flight is dropped, else the loop ends before the next item. Resuming is running the same plan again: the state skips what is done.
#[derive(Debug, Default)]
pub struct Control {
    stop: AtomicBool,
}

impl Control {
    /// A control that does not ask to stop.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
        }
    }

    /// Ask the loop to stop. A download or upload of a file ends at its next chunk; a send or forward that
    /// Telegram is already doing is finished and counted.
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Clear the request.
    pub fn clear(&self) {
        self.stop.store(false, Ordering::SeqCst);
    }

    /// Whether a stop was asked for.
    #[must_use]
    pub fn stop_requested(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// The answer to a watcher of a long call: end it when a stop was asked for.
    pub fn flow(&self) -> ControlFlow<()> {
        if self.stop_requested() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }

    /// [`TransferError::Cancelled`] when a stop was asked for: checked before a step that has sent nothing yet.
    fn check(&self) -> CallResult<()> {
        if self.stop_requested() {
            Err(TransferError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Messages of one content type: moved (now or earlier) and planned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    /// Moved now or in an earlier run.
    pub done: usize,
    /// In the plan.
    pub total: usize,
}

/// Count `items` into their types.
fn tally(kinds: &mut [Tally; ContentKind::ALL.len()], items: &[Message], done: bool) {
    for m in items {
        let slot = ContentKind::ALL
            .iter()
            .zip(kinds.iter_mut())
            .find(|(k, _)| **k == m.kind);
        if let Some((_, t)) = slot {
            if done {
                t.done += 1;
            } else {
                t.total += 1;
            }
        }
    }
}

/// Counters of one run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    /// Items in the plan.
    pub total: usize,
    /// Moved now or in an earlier run.
    pub done: usize,
    /// Of `done`, moved by this run through a server-side forward.
    pub forwarded: usize,
    /// Of `done`, moved by this run as a copy (download and send).
    pub reuploaded: usize,
    /// Failed for good (expired, repeated temporary failure).
    pub failed: usize,
    /// Of `done`, albums (an album counts once in `total` and `done`).
    pub albums: usize,
    /// Of `done`, found moved by an earlier run (nothing was sent for them now).
    pub already: usize,
    /// Bytes of the `done` items.
    pub bytes_done: u64,
    /// Bytes moved by this run (the base of the speed).
    pub bytes_run: u64,
    /// Messages per content type, in the order of [`ContentKind::ALL`]; not part of the JSON summary.
    #[serde(skip)]
    pub kinds: [Tally; ContentKind::ALL.len()],
    /// The page being moved in a page-by-page run, from 1; 0 for a run planned as a whole.
    #[serde(skip)]
    pub chunk: usize,
    /// The newest item that failed for good: its first message id and the short reason (`expired`, `transient`,
    /// `restricted`, `unsupported`, `partial`). The app shows it; not part of the JSON summary.
    #[serde(skip)]
    pub last_failure: Option<(MessageId, &'static str)>,
    /// The source chat refused a forward (it restricts saving content): this run copies from then on. The app shows
    /// it once; not part of the JSON summary.
    #[serde(skip)]
    pub forward_restricted: bool,
    /// The bytes of the file being moved, told between two items; `None` in the report of a handled item. Not part
    /// of the JSON summary.
    #[serde(skip)]
    pub file: Option<FileBytes>,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Every item was handled.
    Finished,
    /// Stopped on request; resume by running again.
    Interrupted,
    /// Telegram asked for a wait too long to sit out: resume after `seconds`.
    FloodWait {
        /// Seconds asked for.
        seconds: u32,
    },
}

/// A run could not go on.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// The state file failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Telegram refused for good (bad session, ban).
    #[error("{0}")]
    Fatal(String),
    /// The saved state belongs to another destination chat.
    #[error("the saved state moves to chat {saved}, not {requested}: use another state file")]
    DestinationMismatch {
        /// Chat in the state.
        saved: ChatId,
        /// Chat asked for.
        requested: ChatId,
    },
}

/// What a run needs besides the account.
#[derive(Debug, Clone, Copy)]
pub struct Job<'a> {
    /// The plan.
    pub plan: &'a CopyPlan,
    /// Destination chat (another chat of the same account).
    pub to: ChatId,
    /// Retry rules.
    pub policy: Policy,
    /// Save the state every this many items (and always on exit).
    pub save_every: usize,
}

/// The counters before the first item: what the plan holds.
fn planned(plan: &CopyPlan) -> Progress {
    let mut progress = Progress {
        total: plan.entries.len(),
        ..Progress::default()
    };
    for entry in &plan.entries {
        tally(&mut progress.kinds, &entry.items, false);
    }
    progress
}

/// Count one unit of the plan as moved, now or earlier.
fn count_moved(entry: &PlanEntry, progress: &mut Progress) {
    progress.done += 1;
    tally(&mut progress.kinds, &entry.items, true);
    progress.albums += usize::from(entry.is_album());
    progress.bytes_done += entry.bytes();
}

/// Count one unit of the plan that this run moved, and how.
fn count_sent(entry: &PlanEntry, used: Method, progress: &mut Progress) {
    count_moved(entry, progress);
    progress.bytes_run += entry.bytes();
    match used {
        Method::Forward => progress.forwarded += 1,
        Method::Reupload => progress.reuploaded += 1,
    }
}

/// The key of this transfer's send ids. A new one is saved before the first send: a run after a crash must give a
/// message the id it had.
fn send_key_of(state: &mut State, store: &mut dyn ResumeStore) -> Result<u64, StoreError> {
    if let Some(key) = state.send_key {
        return Ok(key);
    }
    let key = new_send_key();
    state.send_key = Some(key);
    store.save(state)?;
    Ok(key)
}

/// The messages of the albums that arrived only in part in an earlier run.
fn partial_items(state: &State) -> BTreeSet<(ChatId, MessageId)> {
    state
        .failed
        .iter()
        .filter(|f| f.reason == PARTIAL)
        .map(|f| (f.chat, f.message))
        .collect()
}

/// Run the plan.
pub fn run(
    job: &Job<'_>,
    account: &mut dyn Account,
    store: &mut dyn ResumeStore,
    sleeper: &mut dyn Sleeper,
    control: &Control,
    on_progress: &mut dyn FnMut(&Progress),
) -> Result<(Outcome, Progress), RunError> {
    let mut state = store.load()?;
    match state.destination {
        Some(saved) if saved != job.to => {
            return Err(RunError::DestinationMismatch {
                saved,
                requested: job.to,
            });
        }
        _ => state.destination = Some(job.to),
    }
    let send_key = send_key_of(&mut state, store)?;
    let partial = partial_items(&state);
    let mut progress = planned(job.plan);
    let mut since_save = 0_usize;

    for entry in &job.plan.entries {
        if control.stop_requested() {
            store.save(&state)?;
            return Ok((Outcome::Interrupted, progress));
        }
        // An album is moved whole or not at all, so it is done only when every item is.
        if entry
            .items
            .iter()
            .all(|m| state.done.contains(&(m.chat, m.id)) || state.copied.contains(&m.unique_id))
        {
            count_moved(entry, &mut progress);
            progress.already += 1;
            on_progress(&progress);
            continue;
        }
        // Sending it again would repeat the part that arrived; it is already listed as failed.
        if entry
            .items
            .iter()
            .any(|m| partial.contains(&(m.chat, m.id)))
        {
            progress.failed += 1;
            progress.last_failure = Some((entry.first().id, PARTIAL));
            on_progress(&progress);
            continue;
        }
        let mut saving = SaveBeforeWait {
            inner: &mut *sleeper,
            store: &mut *store,
            state: &state,
            failed: None,
        };
        let before = progress;
        let result = copy_one(
            entry,
            send_key,
            job,
            account,
            &mut saving,
            control,
            &mut progress.forward_restricted,
            &mut |file| {
                on_progress(&Progress {
                    file: Some(file),
                    ..before
                });
                control.flow()
            },
        );
        if let Some(e) = saving.failed {
            // The item may have gone out after the wait: keep its record before giving up.
            if let Ok(used) = result {
                mark_done(entry, used, &mut progress, &mut state);
                if let Err(again) = store.save(&state) {
                    tracing::warn!(error = %again, "the state could not be saved after the wait");
                }
            }
            return Err(e.into());
        }
        match result {
            Ok(used) => mark_done(entry, used, &mut progress, &mut state),
            Err(TransferError::FloodWait { seconds }) => {
                store.save(&state)?;
                return Ok((Outcome::FloodWait { seconds }, progress));
            }
            // It stays unmarked and the next run moves it, under the same send ids: if an earlier attempt arrived
            // after all, Telegram delivers nothing again.
            Err(TransferError::Cancelled) => {
                store.save(&state)?;
                return Ok((Outcome::Interrupted, progress));
            }
            Err(TransferError::Fatal(message)) => {
                store.save(&state)?;
                return Err(RunError::Fatal(message));
            }
            Err(other) => record_failure(entry, &other, &mut progress, &mut state),
        }
        on_progress(&progress);
        since_save += 1;
        if since_save >= job.save_every {
            store.save(&state)?;
            since_save = 0;
        }
    }
    store.save(&state)?;
    Ok((Outcome::Finished, progress))
}

/// Mark one moved unit as done, clear any earlier failure for its messages, and count it.
fn mark_done(entry: &PlanEntry, used: Method, progress: &mut Progress, state: &mut State) {
    for m in &entry.items {
        state.done.insert((m.chat, m.id));
        state.copied.insert(&m.unique_id);
    }
    for m in &entry.items {
        let id = (m.chat, m.id);
        state.failed.retain(|f| (f.chat, f.message) != id);
    }
    count_sent(entry, used, progress);
}

/// Count one item that failed for good and list it in the state.
fn record_failure(
    entry: &PlanEntry,
    error: &TransferError,
    progress: &mut Progress,
    state: &mut State,
) {
    progress.failed += 1;
    progress.last_failure = Some((entry.first().id, reason(error)));
    tracing::warn!(
        message = entry.first().id,
        reason = reason(error),
        "an item failed for good"
    );
    // Every item of a failed album is listed: the next run retries the whole album, except one that arrived in part.
    for m in &entry.items {
        let id = (m.chat, m.id);
        state.failed.retain(|f| (f.chat, f.message) != id);
        state.failed.push(Failure {
            chat: m.chat,
            message: m.id,
            reason: reason(error).to_owned(),
        });
    }
}

fn reason(e: &TransferError) -> &'static str {
    match e {
        TransferError::Expired => "expired",
        TransferError::Transient(_) | TransferError::FloodWait { .. } => "transient",
        TransferError::ForwardRestricted => "restricted",
        TransferError::Unsupported(_) => "unsupported",
        TransferError::Partial(_) => PARTIAL,
        TransferError::Cancelled => "cancelled",
        TransferError::Fatal(_) => "fatal",
    }
}

/// Move one message or album; the method that worked. Every attempt uses the send ids that `send_key` gives, so an
/// attempt whose answer was lost is not repeated at the destination. `restricted` remembers that this chat refused
/// forwarding.
#[expect(
    clippy::too_many_arguments,
    reason = "one private step of `run`; a struct would only rename the borrows it splits"
)]
fn copy_one(
    entry: &PlanEntry,
    send_key: u64,
    job: &Job<'_>,
    account: &mut dyn Account,
    sleeper: &mut dyn Sleeper,
    control: &Control,
    restricted: &mut bool,
    watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
) -> CallResult<Method> {
    let item = entry.first();
    let ids: Vec<_> = entry.items.iter().map(|m| m.id).collect();
    let sends: Vec<_> = entry
        .items
        .iter()
        .map(|m| send_id(send_key, m.chat, m.id))
        .collect();
    if entry.method == Method::Forward && !*restricted {
        let r = retry(&job.policy, sleeper, || {
            account.forward(item.chat, &ids, &sends, job.to)
        });
        match r {
            Ok(()) => return Ok(Method::Forward),
            Err(TransferError::ForwardRestricted) => {
                tracing::info!(
                    chat = item.chat,
                    "forwarding refused, switching to download and copy"
                );
                *restricted = true;
            }
            Err(e) => return Err(e),
        }
    }
    if entry.is_album() {
        // Download everything first: a failure here sends nothing, so no half album reaches the destination.
        let mut files = Vec::with_capacity(entry.items.len());
        for m in &entry.items {
            let data = retry(&job.policy, sleeper, || {
                control.check()?;
                account.download_watched(m, watch)
            })?;
            files.push((m.clone(), data));
        }
        retry(&job.policy, sleeper, || {
            control.check()?;
            account.send_album_watched(&files, &sends, job.to, watch)
        })?;
        return Ok(Method::Reupload);
    }
    let data = retry(&job.policy, sleeper, || {
        control.check()?;
        account.download_watched(item, watch)
    })?;
    let send = send_id(send_key, item.chat, item.id);
    retry(&job.policy, sleeper, || {
        control.check()?;
        account.send_copy_watched(item, data.clone(), send, job.to, watch)
    })?;
    Ok(Method::Reupload)
}

#[cfg(test)]
#[path = "transfer_test.rs"]
mod tests;
