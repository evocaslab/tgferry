//! Optional deletion of the source messages after a move. A separate step after the report: the copy never waits for
//! it, and it only touches messages that the resume state shows as moved (never failed, skipped or left-out ones).

use crate::model::{ChatId, ContentFilter, Message, MessageId};
use crate::resume::State;
use crate::traits::Account;

/// Telegram deletes at most this many messages per call.
const BATCH: usize = 100;

/// What a deletion did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteReport {
    /// Messages asked to delete.
    pub requested: usize,
    /// Messages Telegram confirmed deleted.
    pub deleted: usize,
    /// Why it stopped early (the first refused call), if it did. Never retried by this function.
    pub error: Option<String>,
}

impl DeleteReport {
    /// Messages that are still there.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.requested - self.deleted
    }
}

/// The messages of `chat` that may be deleted: allowed by `filter`, present in `history` and recorded in `state` as
/// moved to the destination, and not recorded as failed. In message order.
#[must_use]
pub fn deletable(
    chat: ChatId,
    history: &[Message],
    filter: &ContentFilter,
    state: &State,
) -> Vec<MessageId> {
    let mut ids: Vec<MessageId> = history
        .iter()
        .filter(|m| m.chat == chat && filter.allows(m.kind))
        .filter(|m| state.done.contains(&(chat, m.id)))
        .filter(|m| {
            !state
                .failed
                .iter()
                .any(|f| f.chat == chat && f.message == m.id)
        })
        .map(|m| m.id)
        .collect();
    ids.sort_unstable();
    ids
}

/// Delete `ids` of `chat`, batch by batch. Stops at the first refused call and reports it; nothing is retried.
pub fn delete_moved(account: &mut dyn Account, chat: ChatId, ids: &[MessageId]) -> DeleteReport {
    delete_moved_while(account, chat, ids, &mut |_| true)
}

/// [`delete_moved`] that tells the caller how far it is: `step` gets the number deleted before every batch, and
/// `false` stops there. What was deleted stays deleted; the rest is left.
pub fn delete_moved_while(
    account: &mut dyn Account,
    chat: ChatId,
    ids: &[MessageId],
    step: &mut dyn FnMut(usize) -> bool,
) -> DeleteReport {
    let mut report = DeleteReport {
        requested: ids.len(),
        deleted: 0,
        error: None,
    };
    for batch in ids.chunks(BATCH) {
        if !step(report.deleted) {
            break;
        }
        match account.delete_messages(chat, batch) {
            Ok(()) => report.deleted += batch.len(),
            Err(e) => {
                tracing::warn!(chat, error = %e, "deleting moved messages stopped");
                report.error = Some(e.to_string());
                break;
            }
        }
    }
    report
}

#[cfg(test)]
#[path = "cleanup_test.rs"]
mod tests;
