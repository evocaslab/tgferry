//! The session lock of one call: a call that finds it held by another operation says so in the activity, so the
//! status bar does not look stuck.

use std::sync::{MutexGuard, TryLockError};

use super::{App, lock};
use crate::activity::Note;
use crate::dto::{ActivityKind, ActivityPhase, ApiError};
use crate::session::Session;

impl App {
    /// The session, waiting for the operation that holds it.
    pub(super) fn lock_session(
        &self,
    ) -> Result<MutexGuard<'_, Option<Box<dyn Session>>>, ApiError> {
        match self.inner.session.try_lock() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::Poisoned(_)) => lock(&self.inner.session),
            Err(TryLockError::WouldBlock) => {
                let note = |phase, text| Note::new(ActivityKind::App, phase, text);
                let op = self.begin(note(ActivityPhase::Start, "activity.session.queued"));
                let guard = lock(&self.inner.session);
                self.note(op, note(ActivityPhase::Ok, "activity.session.free"));
                guard
            }
        }
    }
}

#[cfg(test)]
#[path = "queued_test.rs"]
mod tests;
