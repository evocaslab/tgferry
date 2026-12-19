//! A flood wait while a chat is read outside a transfer (the picker's search, the overview card, a preview, "Show
//! list", "Count all"): counted down on screen, sat out without the session (other calls go on), cancellable, and
//! then the same call is made again.

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tgferry_core::backoff::{self, LONGEST_WAIT, Policy, RetryNotice, Sleeper};
use tgferry_core::model::ChatId;
use tgferry_core::traits::TransferError;

use super::{App, lock, telegram, u32_of};
use crate::activity::{self, Note};
use crate::dto::{ActivityKind, ActivityPhase, ApiError, ConnectionState, ErrorCode, PreviewWait};

/// How often a wait looks for a cancel.
const TICK: Duration = Duration::from_millis(100);

/// The retry rules of a read: any wait is sat out (the user can cancel it); another failure is shown at once.
pub(super) fn read_policy() -> Policy {
    Policy {
        max_flood_wait: LONGEST_WAIT,
        max_attempts: 1,
        ..Policy::default()
    }
}

/// The waits the previews sit out now.
#[derive(Debug, Default)]
pub(super) struct PreviewWaits {
    /// Bumped by a cancel: a preview that began before it stops waiting.
    epoch: u64,
    /// Previews sitting out a wait.
    sleeping: u32,
    /// When the longest of those waits ends (Unix ms).
    resume_at_ms: Option<i64>,
    /// Chats listed so far, while every chat is listed.
    listed: Option<u32>,
    /// Destination messages read so far, while its newest ones are read.
    destination: Option<u32>,
}

impl PreviewWaits {
    /// Stop every wait of a preview.
    pub(super) fn cancel(&mut self) {
        self.epoch += 1;
        self.resume_at_ms = None;
        self.listed = None;
        self.destination = None;
    }

    fn set(&mut self, what: Counted, count: Option<u32>) {
        match what {
            Counted::Chats => self.listed = count,
            Counted::Destination => self.destination = count,
        }
    }

    fn publish(&mut self, resume_at_ms: Option<i64>) {
        if let Some(at) = resume_at_ms {
            self.sleeping = self.sleeping.saturating_add(1);
            self.resume_at_ms = Some(self.resume_at_ms.map_or(at, |old| old.max(at)));
        } else {
            self.sleeping = self.sleeping.saturating_sub(1);
            if self.sleeping == 0 {
                self.resume_at_ms = None;
            }
        }
    }
}

/// What a read outside a transfer counts while it runs.
#[derive(Debug, Clone, Copy)]
pub(super) enum Counted {
    /// Chats, while every chat is listed.
    Chats,
    /// Messages of the destination.
    Destination,
}

/// The reads of one kind of which only the newest counts.
#[derive(Debug, Default)]
pub(super) struct Latest {
    /// The number of the newest read.
    asked: AtomicU64,
    /// When the last wait Telegram gave this kind ends (Unix ms).
    wait_until_ms: AtomicI64,
}

/// Sits out the waits of one read: publishes when each ends and returns early once the read is cancelled.
pub(super) struct ReadSleeper<'a> {
    app: &'a App,
    /// The activity operation of the waits; opened by the first one when the read has none of its own.
    op: Option<u64>,
    cancelled: &'a dyn Fn() -> bool,
    publish: &'a dyn Fn(Option<i64>),
}

impl<'a> ReadSleeper<'a> {
    pub(super) fn new(
        app: &'a App,
        op: Option<u64>,
        cancelled: &'a dyn Fn() -> bool,
        publish: &'a dyn Fn(Option<i64>),
    ) -> Self {
        Self {
            app,
            op,
            cancelled,
            publish,
        }
    }

    fn op(&mut self) -> u64 {
        *self.op.get_or_insert_with(|| self.app.new_op())
    }

    fn sit_out(&mut self, duration: Duration) {
        let millis = i64::try_from(duration.as_millis()).unwrap_or(i64::MAX);
        let resume_at = activity::now_ms().saturating_add(millis);
        (self.publish)(Some(resume_at));
        self.app
            .read_connection(ConnectionState::Waiting, Some(resume_at));
        let started = Instant::now();
        while started.elapsed() < duration && !(self.cancelled)() {
            std::thread::sleep(TICK.min(duration.saturating_sub(started.elapsed())));
        }
        (self.publish)(None);
        self.app.read_connection(ConnectionState::Connected, None);
        if !(self.cancelled)() {
            let op = self.op();
            self.app.note(
                op,
                Note::new(
                    ActivityKind::Preview,
                    ActivityPhase::Progress,
                    "activity.wait.over",
                ),
            );
        }
    }
}

impl Sleeper for ReadSleeper<'_> {
    fn sleep(&mut self, duration: Duration) {
        self.sit_out(duration);
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        let op = self.op();
        self.app.note(
            op,
            Note {
                kind: ActivityKind::Preview,
                ..activity::retry_note(notice)
            },
        );
    }

    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn flooded(&mut self, seconds: u32) {
        let op = self.op();
        self.app
            .flood_seen(Some(op), ActivityKind::Preview, seconds);
    }
}

impl App {
    /// The link state during a read's wait; a transfer has the last word on it.
    fn read_connection(&self, state: ConnectionState, wait_until_ms: Option<i64>) {
        if self.inner.transfer.lock().is_ok_and(|slot| !slot.busy) {
            self.set_connection(state, wait_until_ms);
        }
    }

    /// Run the preview `call` of chat `from` through [`App::read_through_waits`]; while another read waits, one that
    /// has to read this history does not ask Telegram before that wait ends.
    pub(super) fn preview_through_waits<T>(
        &self,
        from: ChatId,
        call: impl FnMut() -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let pending = lock(&self.inner.preview_waits)?.resume_at_ms;
        let hold = match pending {
            Some(at) if lock(&self.inner.histories)?.get(from).is_none() => Some(at),
            _ => None,
        };
        self.read_through_waits(hold, &|| false, call)
    }

    /// Run a read of which only the newest counts (the chat search, the overview card): a newer one of the same
    /// `group` ends the wait of an older one, and with `hold` does not ask Telegram before the time it gave.
    pub(super) fn latest_through_waits<T>(
        &self,
        group: &Latest,
        hold: bool,
        mut call: impl FnMut() -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let mine = group.asked.fetch_add(1, Ordering::SeqCst) + 1;
        let until = group.wait_until_ms.load(Ordering::SeqCst);
        let hold = (hold && until > activity::now_ms()).then_some(until);
        let stale = || group.asked.load(Ordering::SeqCst) != mine;
        self.read_through_waits(hold, &stale, || {
            let result = call();
            if let Err(ApiError {
                wait_seconds: Some(seconds),
                ..
            }) = &result
            {
                let millis = (i64::from(*seconds) + 1) * 1000;
                group
                    .wait_until_ms
                    .store(activity::now_ms() + millis, Ordering::SeqCst);
            }
            result
        })
    }

    /// Run `call`; a flood wait it ends with is sat out and the call made again. `call` takes the session itself, so
    /// nothing is held during a wait. With `hold` the first call waits until then. The wait ends early on a cancel or
    /// once the read is `stale`.
    pub(super) fn read_through_waits<T>(
        &self,
        hold: Option<i64>,
        stale: &dyn Fn() -> bool,
        mut call: impl FnMut() -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let epoch = lock(&self.inner.preview_waits)?.epoch;
        let cancelled = || {
            stale()
                || self
                    .inner
                    .preview_waits
                    .lock()
                    .map_or(true, |w| w.epoch != epoch)
        };
        let publish = |at| {
            if let Ok(mut waits) = self.inner.preview_waits.lock() {
                waits.publish(at);
            }
        };
        let mut sleeper = ReadSleeper::new(self, None, &cancelled, &publish);
        // Another read is waiting and this one has to ask Telegram too: not before the time Telegram gave.
        if let Some(at) = hold {
            let left = u64::try_from(at.saturating_sub(activity::now_ms())).unwrap_or(0);
            sleeper.sit_out(Duration::from_millis(left));
            if cancelled() {
                let seconds = u32::try_from(left.div_ceil(1000)).unwrap_or(u32::MAX);
                return Err(telegram(&TransferError::FloodWait { seconds }));
            }
        }
        let end = backoff::retry(&read_policy(), &mut sleeper, || match call() {
            Err(ApiError {
                code: ErrorCode::FloodWait,
                wait_seconds: Some(seconds),
                ..
            }) => Err(TransferError::FloodWait { seconds }),
            other => Ok(other),
        })
        .unwrap_or_else(|e| Err(telegram(&e)));
        if let Some(op) = sleeper.op {
            let note = match &end {
                _ if cancelled() => Note::new(
                    ActivityKind::Preview,
                    ActivityPhase::Cancel,
                    "activity.wait.cancelled",
                ),
                Ok(_) => Note::new(
                    ActivityKind::Preview,
                    ActivityPhase::Ok,
                    "activity.preview.continued",
                ),
                Err(e) => Note::failed(ActivityKind::Preview, e),
            };
            self.note(op, note);
        }
        end
    }

    /// Run `read`, which reports how far it is; [`App::preview_wait`] shows the count and [`App::preview_cancel`]
    /// ends it. A read that gave up this way is "stopped", not a failure of Telegram.
    pub(super) fn counted<T>(
        &self,
        what: Counted,
        read: impl FnOnce(&mut dyn FnMut(usize) -> ControlFlow<()>) -> Result<T, TransferError>,
    ) -> Result<T, ApiError> {
        let epoch = lock(&self.inner.preview_waits)?.epoch;
        let mut watch = |count: usize| match self.inner.preview_waits.lock() {
            Ok(mut waits) if waits.epoch == epoch => {
                waits.set(what, Some(u32_of(count)));
                ControlFlow::Continue(())
            }
            _ => ControlFlow::Break(()),
        };
        let result = read(&mut watch);
        lock(&self.inner.preview_waits)?.set(what, None);
        result.map_err(|e| match e {
            TransferError::Cancelled => {
                ApiError::new(ErrorCode::ReadStopped, "stopped by the user")
            }
            e => telegram(&e),
        })
    }

    /// Whether a preview sits out a wait now, when it ends and how far its counted reads are; polled while a
    /// preview is out.
    pub fn preview_wait(&self) -> Result<PreviewWait, ApiError> {
        let waits = lock(&self.inner.preview_waits)?;
        Ok(PreviewWait {
            resume_at_ms: waits.resume_at_ms,
            listed: waits.listed,
            destination: waits.destination,
        })
    }

    /// Give up the waiting and the counted previews; a waiting one answers with the flood wait it was sitting out.
    pub fn preview_cancel(&self) -> Result<PreviewWait, ApiError> {
        lock(&self.inner.preview_waits)?.cancel();
        self.preview_wait()
    }
}

#[cfg(test)]
#[path = "reading_test.rs"]
mod tests;
