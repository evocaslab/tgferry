//! Telegram's waits as a normal part of a transfer: a countdown, going on by itself when it ends (never earlier),
//! pause and cancel during it, and the waiting transfer kept across a restart.
//!
//! Two ways to wait. Inside a run the retry loop sleeps here, holding the session, and repeats the same call. When a
//! run has ended with a wait still ahead (or the app was restarted), a timer holds only the request and starts it
//! again when the time comes; nothing is asked of Telegram meanwhile.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tgferry_core::backoff::{self, LONGEST_WAIT, Policy, RetryNotice, RetryReason, Sleeper};
use tgferry_core::model::{ChatId, ContentFilter, Message};
use tgferry_core::overview;
use tgferry_core::present::{self, Present};
use tgferry_core::traits::{Account, CallResult, TransferError};

use super::{App, idle, lock, u32_of};
use crate::activity::{self, Note};
use crate::dto::{
    ActivityKind, ActivityPhase, ApiError, ConnectionState, ErrorCode, TransferRequest,
    TransferState, TransferStatus,
};
use crate::pending::{self, Pending};

/// How often a wait looks for a pause or a cancel.
const TICK: Duration = Duration::from_millis(100);
/// With "continue by itself" off, only waits this short are sat out.
const SHORT: Duration = Duration::from_mins(1);

/// The retry rules of a transfer.
pub(super) fn policy_of(request: &TransferRequest) -> Policy {
    Policy {
        max_flood_wait: if request.continues() {
            LONGEST_WAIT
        } else {
            SHORT
        },
        ..Policy::default()
    }
}

/// The end of a run stopped by a wait before it moved anything.
pub(super) fn flood_end(seconds: u32) -> TransferStatus {
    TransferStatus {
        state: TransferState::FloodWait,
        wait_seconds: Some(seconds),
        ..idle()
    }
}

impl App {
    /// The source's messages of the ticked kinds and what the destination already holds; `None` when the user stopped
    /// the reading. The status shows how many messages are read, and a wait is sat out like any other.
    pub(super) fn read_both(
        &self,
        account: &mut dyn Account,
        op: u64,
        policy: &Policy,
        (from, kinds): (ChatId, &ContentFilter),
        to: ChatId,
    ) -> CallResult<Option<(Vec<Message>, Present)>> {
        self.note(
            op,
            Note::new(
                ActivityKind::Transfer,
                ActivityPhase::Progress,
                "activity.transfer.reading",
            ),
        );
        let mut sleeper = ActivitySleeper::new(self, op);
        let read = overview::read_all(account, from, policy, &mut sleeper, &mut |read| {
            self.set_status(TransferStatus {
                state: TransferState::Running,
                reading: Some(u32_of(read)),
                ..idle()
            });
            !self.inner.control.stop_requested()
        })?;
        let Some(mut messages) = read else {
            return Ok(None);
        };
        let read = u32_of(messages.len());
        messages.retain(|m| kinds.allows(m.kind));
        // What an interrupted earlier run (or the user) already put in the destination is not sent again.
        let mut watch = |seen: usize| {
            self.set_status(TransferStatus {
                state: TransferState::Running,
                reading: Some(read),
                reading_destination: Some(u32_of(seen)),
                ..idle()
            });
            self.inner.control.flow()
        };
        let present = backoff::retry(policy, &mut sleeper, || {
            present::read_watched(account, to, &mut watch)
        });
        match present {
            // Stopped while the destination was read, or during the wait before a retry.
            Err(TransferError::Cancelled) => Ok(None),
            present => Ok(Some((messages, present?))),
        }
    }
}

/// The moment a wait of `seconds` that starts now ends, with the margin of the retry rules.
fn ends_at(seconds: u32) -> i64 {
    let margin = Policy::default().flood_margin.as_secs();
    let wait = u64::from(seconds).saturating_add(margin);
    activity::now_ms().saturating_add(i64::try_from(wait.saturating_mul(1000)).unwrap_or(i64::MAX))
}

fn waiting_note(key: &'static str, seconds: u32) -> Note {
    Note::new(ActivityKind::Transfer, ActivityPhase::Retry, key).args([seconds])
}

/// A shorter wait inside a run is not worth a system notification.
const NOTIFY_AFTER: Duration = Duration::from_secs(30);

/// Sleeps like the thread sleeper and tells the activity why it waits.
pub(super) struct ActivitySleeper<'a> {
    app: &'a App,
    op: u64,
    flood: bool,
}

impl<'a> ActivitySleeper<'a> {
    pub(super) const fn new(app: &'a App, op: u64) -> Self {
        Self {
            app,
            op,
            flood: false,
        }
    }
}

impl Sleeper for ActivitySleeper<'_> {
    fn sleep(&mut self, duration: Duration) {
        let flood = std::mem::take(&mut self.flood);
        let started = Instant::now();
        // Short steps, so a pause or a cancel ends the wait, after a temporary failure too.
        while started.elapsed() < duration {
            if self.app.inner.control.stop_requested() {
                return;
            }
            std::thread::sleep(TICK.min(duration.saturating_sub(started.elapsed())));
        }
        if flood {
            self.app.wait_over(self.op, duration);
        }
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        if let RetryReason::FloodWait { seconds } = notice.reason {
            self.flood = true;
            let wait = i64::try_from(notice.wait.as_millis()).unwrap_or(i64::MAX);
            self.app
                .wait_began(seconds, activity::now_ms().saturating_add(wait));
        }
        self.app.note(self.op, activity::retry_note(notice));
    }

    fn cancelled(&self) -> bool {
        self.app.inner.control.stop_requested()
    }

    fn flooded(&mut self, seconds: u32) {
        self.app
            .flood_seen(Some(self.op), ActivityKind::Transfer, seconds);
    }
}

impl App {
    /// Count a wait Telegram asked for and say so: how long, how many in the last hour, and whether that is a risk.
    pub(super) fn flood_seen(&self, op: Option<u64>, kind: ActivityKind, seconds: u32) {
        let Ok(recent) = self
            .inner
            .waits
            .lock()
            .map(|mut log| log.record(seconds, activity::now_ms()))
        else {
            return;
        };
        let key = if recent.at_risk {
            "activity.wait.risk"
        } else {
            "activity.wait.count"
        };
        let note = Note::new(kind, ActivityPhase::Retry, key).args([seconds, recent.count]);
        match op {
            Some(op) => self.note(op, note),
            None => self.single(note),
        }
    }

    /// Count the flood wait `result` ends with, if any, and hand the result on unchanged. For a call that is not
    /// retried (a login step, the lookup of a start): Telegram's wait reaches the user as an error, and it still
    /// counts toward the waits of the last hour.
    pub(super) fn counted_flood<T>(
        &self,
        op: Option<u64>,
        kind: ActivityKind,
        result: Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        if let Err(ApiError {
            code: ErrorCode::FloodWait,
            wait_seconds: Some(seconds),
            ..
        }) = &result
        {
            self.flood_seen(op, kind, *seconds);
        }
        result
    }

    /// The status with the waits of the last hour, as they are now.
    pub(super) fn with_waits(&self, mut status: TransferStatus) -> TransferStatus {
        if let Ok(log) = self.inner.waits.lock() {
            let recent = log.recent(activity::now_ms());
            status.waits_last_hour = recent.count;
            status.at_risk = recent.at_risk;
        }
        status
    }

    fn pending_file(&self) -> PathBuf {
        let mode = if self.inner.demo { "demo" } else { "real" };
        self.inner.paths.data.join(format!("waiting-{mode}.json"))
    }

    /// Keep the waiting transfer of the slot on disk.
    pub(super) fn keep(
        &self,
        request: Option<&TransferRequest>,
        status: &TransferStatus,
        auto: bool,
    ) {
        if let Some(request) = request {
            let waiting = Pending {
                request: request.clone(),
                status: status.clone(),
                auto,
            };
            pending::save(&self.pending_file(), &waiting);
        }
    }

    pub(super) fn forget_waiting(&self) {
        pending::remove(&self.pending_file());
    }

    /// The running transfer starts to sit out a wait.
    fn wait_began(&self, seconds: u32, resume_at_ms: i64) {
        self.set_connection(ConnectionState::Waiting, Some(resume_at_ms));
        let Ok(mut slot) = self.inner.transfer.lock() else {
            return;
        };
        if !slot.busy {
            return;
        }
        slot.status.state = TransferState::Waiting;
        slot.status.wait_seconds = Some(seconds);
        slot.status.resume_at_ms = Some(resume_at_ms);
        slot.status.eta_seconds = None;
        slot.status.speed_bps = 0;
        self.keep(slot.request.as_ref(), &slot.status, true);
    }

    /// The wait is over: the same call is made again. A long one is also a system notification: the user has
    /// likely looked away.
    fn wait_over(&self, op: u64, waited: Duration) {
        if waited >= NOTIFY_AFTER {
            self.notify("notify.resumed");
        }
        self.set_connection(ConnectionState::Connected, None);
        if let Ok(mut slot) = self.inner.transfer.lock()
            && slot.busy
        {
            slot.status.state = TransferState::Running;
            slot.status.wait_seconds = None;
            slot.status.resume_at_ms = None;
            // Running again: still saved, so a close during the run can be resumed.
            self.keep(slot.request.as_ref(), &slot.status, false);
        }
        self.note(
            op,
            Note::new(
                ActivityKind::Transfer,
                ActivityPhase::Progress,
                "activity.wait.over",
            ),
        );
    }

    /// The end of a run: keep, arm or forget its wait, then publish the end state.
    pub(super) fn settle(&self, op: u64, mut status: TransferStatus) {
        let stopped = self.inner.control.stop_requested();
        let Ok(mut slot) = self.inner.transfer.lock() else {
            return;
        };
        slot.busy = false;
        if std::mem::take(&mut slot.cancel) {
            slot.status = idle();
            slot.request = None;
            slot.report = None;
            self.forget_waiting();
            drop(slot);
            self.set_connection(ConnectionState::Connected, None);
            self.note(
                op,
                Note::new(
                    ActivityKind::Transfer,
                    ActivityPhase::Cancel,
                    "activity.transfer.cancelled",
                ),
            );
            return;
        }
        if status.state != TransferState::FloodWait {
            if status.state == TransferState::Paused {
                // A pause is not an end: the request stays for Resume, also after a restart.
                self.keep(slot.request.as_ref(), &status, false);
            } else {
                self.forget_waiting();
            }
            self.note(op, activity::transfer_end(&status));
            slot.status = status;
            return;
        }
        let seconds = status.wait_seconds.unwrap_or(0);
        // A wait cut short by a pause keeps its own end; a new one starts now.
        let resume_at = slot.status.resume_at_ms.unwrap_or_else(|| ends_at(seconds));
        status.resume_at_ms = Some(resume_at);
        let request = slot.request.clone();
        let auto = !stopped
            && request.as_ref().is_some_and(TransferRequest::continues)
            && Duration::from_secs(u64::from(seconds)) <= LONGEST_WAIT;
        if stopped {
            status.state = TransferState::Paused;
        } else if auto {
            status.state = TransferState::Waiting;
        }
        self.note(op, activity::transfer_end(&status));
        if auto {
            self.arm(&mut slot, status);
        } else {
            self.keep(request.as_ref(), &status, false);
            slot.status = status;
        }
        drop(slot);
        self.set_connection(ConnectionState::Waiting, Some(resume_at));
    }

    /// Start the timer that runs the slot's request again at `status.resume_at_ms`.
    pub(super) fn arm(&self, slot: &mut super::Slot, mut status: TransferStatus) {
        let (Some(request), Some(resume_at)) = (slot.request.clone(), status.resume_at_ms) else {
            slot.status = status;
            return;
        };
        status.state = TransferState::Waiting;
        slot.status = status;
        slot.round += 1;
        let round = slot.round;
        self.keep(Some(&request), &slot.status, true);
        let app = self.clone();
        slot.handle = Some(std::thread::spawn(move || {
            app.resume_at(round, resume_at, &request);
        }));
    }

    /// The timer thread: gives up when a pause, a cancel or a new start came first.
    fn resume_at(&self, round: u64, resume_at: i64, request: &TransferRequest) {
        let current = || {
            self.inner
                .transfer
                .lock()
                .is_ok_and(|slot| slot.round == round)
        };
        while activity::now_ms() < resume_at {
            if !current() {
                return;
            }
            std::thread::sleep(TICK);
        }
        if !current() {
            return;
        }
        // Said and over: the run that follows is its own operation.
        let op = self.begin(Note::new(
            ActivityKind::Transfer,
            ActivityPhase::Ok,
            "activity.wait.over",
        ));
        self.set_connection(ConnectionState::Connected, None);
        let launched = self.launch(request);
        if launched.is_ok() {
            self.notify("notify.resumed");
        }
        if let Err(e) = launched {
            if let Some(waits) = e
                .wait_seconds
                .and_then(|seconds| self.wait_again(round, request, seconds, op))
            {
                self.note(op, activity::transfer_end(&waits));
                return;
            }
            self.note(op, Note::failed(ActivityKind::Transfer, &e));
            if let Ok(mut slot) = self.inner.transfer.lock()
                && slot.round == round
            {
                slot.status.state = TransferState::FloodWait;
                slot.status.message = Some(e.message);
                self.keep(Some(request), &slot.status, false);
            }
        }
    }

    /// At start: bring back the transfer that was waiting when the app closed.
    pub(super) fn restore_waiting(&self) {
        let saved = match pending::load_checked(&self.pending_file()) {
            Ok(Some(saved)) => saved,
            Ok(None) => return,
            Err(why) => {
                // Kept aside, never overwritten or removed by a later run; the user is told.
                pending::set_aside(&self.pending_file());
                let key = match why {
                    pending::Rejected::Unreadable => "activity.wait.unreadable",
                    pending::Rejected::Newer(_) => "activity.wait.newer",
                };
                self.single(Note::new(ActivityKind::Transfer, ActivityPhase::Retry, key));
                return;
            }
        };
        let mut saved = saved;
        if saved.status.state == TransferState::Running {
            // The app was closed in the middle of a run: offer Resume, never start by itself.
            saved.status.state = TransferState::Paused;
            saved.auto = false;
        }
        let resume_at = saved.status.resume_at_ms;
        let seconds = u32_of(saved.status.wait_seconds.unwrap_or(0));
        let Ok(mut slot) = self.inner.transfer.lock() else {
            return;
        };
        slot.request = Some(saved.request);
        if saved.auto {
            self.arm(&mut slot, saved.status);
            drop(slot);
            self.set_connection(ConnectionState::Waiting, resume_at);
            self.begin(waiting_note("activity.wait.restored", seconds));
        } else {
            slot.status = saved.status;
        }
    }

    /// Continue a transfer that stopped. While Telegram's wait still runs, this arms the timer instead of calling
    /// early.
    pub fn transfer_resume(&self) -> Result<TransferStatus, ApiError> {
        let mut slot = lock(&self.inner.transfer)?;
        let Some(request) = slot.request.clone() else {
            return Err(ApiError::new(ErrorCode::Invalid, "nothing to resume"));
        };
        let waits = slot
            .status
            .resume_at_ms
            .is_some_and(|at| at > activity::now_ms());
        if !slot.busy && waits {
            if slot.status.state != TransferState::Waiting {
                let status = slot.status.clone();
                self.arm(&mut slot, status);
            }
            let status = slot.status.clone();
            drop(slot);
            return Ok(self.with_waits(status));
        }
        let round = slot.round;
        drop(slot);
        self.launch(&request)
            .or_else(|e| {
                e.wait_seconds
                    .and_then(|seconds| {
                        let op = self.begin(Note::new(
                            ActivityKind::Transfer,
                            ActivityPhase::Progress,
                            "activity.wait.resume",
                        ));
                        self.wait_again(round, &request, seconds, op)
                    })
                    .ok_or(e)
            })
            .map(|status| self.with_waits(status))
    }

    /// Telegram asked to wait while a resume looked the chats up: count it down like any other wait. `None` when a
    /// pause, a cancel or a new start came first.
    fn wait_again(
        &self,
        round: u64,
        request: &TransferRequest,
        seconds: u32,
        op: u64,
    ) -> Option<TransferStatus> {
        self.flood_seen(Some(op), ActivityKind::Transfer, seconds);
        let mut slot = self.inner.transfer.lock().ok()?;
        if slot.busy || slot.round != round {
            return None;
        }
        let resume_at = ends_at(seconds);
        let mut status = slot.status.clone();
        status.state = TransferState::FloodWait;
        status.wait_seconds = Some(seconds);
        status.resume_at_ms = Some(resume_at);
        status.message = None;
        if request.continues() && Duration::from_secs(u64::from(seconds)) <= LONGEST_WAIT {
            self.arm(&mut slot, status);
        } else {
            self.keep(Some(request), &status, false);
            slot.status = status;
        }
        let waits = slot.status.clone();
        drop(slot);
        self.set_connection(ConnectionState::Waiting, Some(resume_at));
        Some(waits)
    }

    /// Stop: a running transfer drops the file in flight (a send already started is finished), a waiting one stops
    /// at once. Resume continues it.
    pub fn transfer_pause(&self) -> Result<TransferStatus, ApiError> {
        let mut slot = lock(&self.inner.transfer)?;
        let mut stopped_wait = false;
        if slot.busy {
            self.inner.control.request_stop();
        } else if slot.status.state == TransferState::Waiting {
            slot.round += 1;
            slot.status.state = TransferState::Paused;
            self.keep(slot.request.as_ref(), &slot.status, false);
            stopped_wait = true;
        }
        let status = slot.status.clone();
        drop(slot);
        if stopped_wait {
            self.single(activity::transfer_end(&status));
        }
        Ok(self.with_waits(status))
    }

    /// Give the transfer up: nothing goes on by itself. The record of what was moved stays, so a later start of the
    /// same chats sends nothing twice.
    pub fn transfer_cancel(&self) -> Result<TransferStatus, ApiError> {
        let mut slot = lock(&self.inner.transfer)?;
        let mut gave_up_wait = false;
        if slot.busy {
            slot.cancel = true;
            self.inner.control.request_stop();
        } else {
            gave_up_wait = slot.status.state == TransferState::Waiting;
            slot.round += 1;
            slot.status = idle();
            slot.request = None;
            slot.report = None;
            self.forget_waiting();
            self.set_connection(ConnectionState::Connected, None);
        }
        let status = slot.status.clone();
        drop(slot);
        if gave_up_wait {
            self.single(Note::new(
                ActivityKind::Transfer,
                ActivityPhase::Cancel,
                "activity.transfer.cancelled",
            ));
        }
        Ok(self.with_waits(status))
    }
}

#[cfg(test)]
#[path = "waiting_test.rs"]
mod tests;
