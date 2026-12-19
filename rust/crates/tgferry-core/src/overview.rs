//! A quick look at one chat, so a user who picks a chat with a long history sees within a few seconds that it holds
//! something and that it is the right one: counts per content kind without reading the history
//! ([`Account::chat_counts`]), the newest few messages ([`Account::peek`]), and a history walk that stops at a time
//! budget ([`read_within`]) and says how far it got.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::backoff::{self, Policy, Sleeper};
use crate::model::{ChatId, ContentKind, Message, MessageId};
use crate::traits::{Account, CallResult, TransferError};

/// How many of the newest messages the overview shows.
pub const PEEK_LIMIT: usize = 5;
/// The longest a peeked text or caption is, in characters (one line; the rest is cut with an ellipsis).
pub const PEEK_TEXT_MAX: usize = 120;
/// How long a preview walks a history before it answers with what it found (a lower bound).
pub const WALK_BUDGET: Duration = Duration::from_secs(3);
/// Messages asked per page of a walk (Telegram's page size).
pub const PAGE: usize = 100;

/// Messages per content kind of one chat, counted without reading its history. No sizes: those need the history.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatCounts {
    /// All messages of the chat.
    pub total: u64,
    /// Messages per kind; a kind that is absent has none.
    pub kinds: BTreeMap<ContentKind, u64>,
    /// The counts are exact. Telegram's per-filter counters do not match the kinds one to one (stickers, links,
    /// "other" have no counter of their own), so the real client's counts are close, not exact.
    pub exact: bool,
}

impl ChatCounts {
    /// The count of one kind (0 when absent).
    #[must_use]
    pub fn get(&self, kind: ContentKind) -> u64 {
        self.kinds.get(&kind).copied().unwrap_or_default()
    }

    /// Exact counts from messages at hand.
    #[must_use]
    pub fn of_messages(messages: &[Message]) -> Self {
        let mut kinds = BTreeMap::new();
        for m in messages {
            *kinds.entry(m.kind).or_insert(0) += 1;
        }
        Self {
            total: u64::try_from(messages.len()).unwrap_or(u64::MAX),
            kinds,
            exact: true,
        }
    }

    /// Counts from Telegram's counters: `total` messages, `counted` per kind (a kind may come from several
    /// counters, they add up); text is what the counters leave over. Never exact.
    #[must_use]
    pub fn from_counters(total: u64, counted: &[(ContentKind, u64)]) -> Self {
        let mut kinds = BTreeMap::new();
        for (kind, n) in counted {
            if *n > 0 {
                *kinds.entry(*kind).or_insert(0) += n;
            }
        }
        let files: u64 = kinds.values().sum();
        let text = total.saturating_sub(files);
        if text > 0 {
            kinds.insert(ContentKind::Text, text);
        }
        Self {
            total: total.max(files),
            kinds,
            exact: false,
        }
    }
}

/// One of the newest messages of a chat, as the overview shows it: nothing is downloaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peek {
    /// Message id.
    pub id: MessageId,
    /// When it was sent (Unix seconds); 0 when unknown.
    pub date: i64,
    /// What it is.
    pub kind: ContentKind,
    /// Who sent it (a name), when the client knows.
    pub sender: Option<String>,
    /// The text or caption as one line, at most [`PEEK_TEXT_MAX`] characters.
    pub text: Option<String>,
    /// The file name of a document.
    pub file_name: Option<String>,
    /// The file size in bytes (0 without a file).
    pub size: u64,
}

impl Peek {
    /// The peek of a message the core already read (no sender: [`Message`] does not carry one).
    #[must_use]
    pub fn of_message(m: &Message) -> Self {
        Self {
            id: m.id,
            date: m.date,
            kind: m.kind,
            sender: None,
            text: m.caption.as_deref().and_then(one_line),
            file_name: m.file_name.clone(),
            size: m.size,
        }
    }
}

/// `text` as one line (line breaks become spaces, runs of spaces one), cut at [`PEEK_TEXT_MAX`] characters with an
/// ellipsis; `None` when nothing is left.
#[must_use]
pub fn one_line(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let line = words.join(" ");
    if line.chars().count() <= PEEK_TEXT_MAX {
        return Some(line);
    }
    let mut cut: String = line.chars().take(PEEK_TEXT_MAX - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    Some(cut)
}

/// One page of a history walk, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryPage {
    /// The messages of the page, newest first (service messages left out).
    pub messages: Vec<Message>,
    /// Where the next (older) page starts: the messages before this id. `None`: the history ended.
    pub next: Option<MessageId>,
}

/// What a walk within a budget read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// The messages read, oldest first: the whole history when `complete`, else its newest part.
    pub messages: Vec<Message>,
    /// The walk reached the oldest message. False: it stopped at the budget, so every count is a lower bound.
    pub complete: bool,
}

/// Walk the history of `chat` newest first, page by page, until it ends or `budget` has passed (measured with
/// `now`, so a test can drive the clock). At least one page is always read.
///
/// # Errors
/// Whatever the client's [`Account::history_page`] call fails with.
pub fn read_within(
    account: &mut dyn Account,
    chat: crate::model::ChatId,
    budget: Duration,
    now: &mut dyn FnMut() -> Instant,
) -> CallResult<History> {
    let start = now();
    let mut newest_first = Vec::new();
    let mut before = None;
    let complete = loop {
        let page = account.history_page(chat, before, PAGE)?;
        newest_first.extend(page.messages);
        match page.next {
            None => break true,
            Some(next) => before = Some(next),
        }
        if now().saturating_duration_since(start) >= budget {
            break false;
        }
    };
    newest_first.reverse();
    tracing::info!(
        chat,
        messages = newest_first.len(),
        complete,
        "history walked"
    );
    Ok(History {
        messages: newest_first,
        complete,
    })
}

/// The whole history of `chat`, oldest first, read page by page so the user sees it grow and can stop it. `step` gets
/// the number of messages read so far before every page; `false` stops the read (`None`). A wait or a network error
/// repeats only the page it hit.
///
/// # Errors
/// Whatever [`Account::history_page`] still fails with after the retries of `policy`.
pub fn read_all(
    account: &mut dyn Account,
    chat: ChatId,
    policy: &Policy,
    sleeper: &mut dyn Sleeper,
    step: &mut dyn FnMut(usize) -> bool,
) -> CallResult<Option<Vec<Message>>> {
    let mut newest_first = Vec::new();
    let mut before = None;
    loop {
        if sleeper.cancelled() || !step(newest_first.len()) {
            return Ok(None);
        }
        let page =
            match backoff::retry(policy, sleeper, || account.history_page(chat, before, PAGE)) {
                // Stopped during the wait before a retry.
                Err(TransferError::Cancelled) => return Ok(None),
                page => page?,
            };
        newest_first.extend(page.messages);
        match page.next {
            None => break,
            Some(next) => before = Some(next),
        }
    }
    newest_first.reverse();
    tracing::info!(chat, messages = newest_first.len(), "history read");
    Ok(Some(newest_first))
}

#[cfg(test)]
#[path = "overview_test.rs"]
mod tests;
