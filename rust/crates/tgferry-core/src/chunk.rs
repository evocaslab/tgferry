//! Big chats: pick messages by a search query, read them one page at a time and copy page by page, with a cursor in the
//! resume state so a stopped run goes on where it was.
//!
//! One page of messages is in memory at a time (the plan of that page, then it is dropped); the state keeps ids only.
//! The whole chat is never listed by this path: [`Account::messages_page`] asks for `page_size` matches after a cursor.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::backoff::{self, Policy, RetryNotice, RetryReason, Sleeper};
use crate::dedupe::Dedupe;
use crate::model::{ALBUM_MAX, ChatId, ChatInfo, ContentFilter, Message, MessageId};
use crate::plan;
use crate::present::{self, Present};
use crate::resume::{ResumeStore, StoreError};
use crate::traits::{Account, CallResult, TransferError};
use crate::transfer::{self, Control, Job, Outcome, Progress, RunError};

/// The smallest page: two albums, so a page cut inside an album still holds something to move.
pub const MIN_PAGE: usize = 2 * ALBUM_MAX;
/// The page size when none is asked for.
pub const DEFAULT_PAGE: usize = 500;

/// What to pick from a chat: the kinds, a date range (Unix seconds, both ends included) and a text the caption must
/// contain (case ignored). The real client turns it into one server-side search; the fake reads its own list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    /// Kinds to pick.
    pub filter: ContentFilter,
    /// Sent at or after this time.
    pub since: Option<i64>,
    /// Sent at or before this time.
    pub until: Option<i64>,
    /// The caption or text contains this (case ignored); empty counts as absent.
    pub text: Option<String>,
}

impl Query {
    /// Every message of the kinds `filter` allows.
    #[must_use]
    pub const fn of_kinds(filter: ContentFilter) -> Self {
        Self {
            filter,
            since: None,
            until: None,
            text: None,
        }
    }

    /// Whether `message` is picked.
    #[must_use]
    pub fn matches(&self, message: &Message) -> bool {
        if !self.filter.allows(message.kind)
            || self.since.is_some_and(|s| message.date < s)
            || self.until.is_some_and(|u| message.date > u)
        {
            return false;
        }
        match self
            .text
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            None => true,
            Some(needle) => message
                .caption
                .as_deref()
                .is_some_and(|c| c.to_lowercase().contains(&needle.to_lowercase())),
        }
    }

    /// A short stable text that names the query: a saved cursor belongs to it and is ignored for another one.
    #[must_use]
    pub fn key(&self) -> String {
        format!("{self:?}")
    }
}

/// One page of a search, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessagePage {
    /// Matches of this page, in id order.
    pub messages: Vec<Message>,
    /// Where the next page starts (the matches after this id). `None`: nothing more matches.
    pub next: Option<MessageId>,
}

/// The page of `history` (any order) after `after`: at most `limit` matches of `query`, oldest first. What
/// [`Account::messages_page`] does by default and what the fake does.
#[must_use]
pub fn page_after(
    history: &[Message],
    query: &Query,
    after: Option<MessageId>,
    limit: usize,
) -> MessagePage {
    let mut found: Vec<&Message> = history
        .iter()
        .filter(|m| after.is_none_or(|a| m.id > a) && query.matches(m))
        .collect();
    found.sort_by_key(|m| m.id);
    let more = found.len() > limit;
    found.truncate(limit);
    let messages: Vec<Message> = found.into_iter().cloned().collect();
    let next = if more {
        messages.last().map(|m| m.id)
    } else {
        None
    };
    MessagePage { messages, next }
}

/// The saved place of a chunked copy: the messages up to `after` of the source are handled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    /// Source chat.
    pub chat: ChatId,
    /// [`Query::key`] of the run that saved it.
    pub query: String,
    /// Last handled message id.
    pub after: MessageId,
}

/// A chunked copy.
#[derive(Debug, Clone, Copy)]
pub struct ChunkJob<'a> {
    /// The source chat.
    pub source: &'a ChatInfo,
    /// Destination chat.
    pub to: ChatId,
    /// What to pick.
    pub query: &'a Query,
    /// Matches per page (at least [`MIN_PAGE`]).
    pub page_size: usize,
    /// Send copies without the source label even where forwarding works.
    pub copy_without_label: bool,
    /// Retry rules.
    pub policy: Policy,
    /// Ignore a saved cursor and start from the oldest message (what is already moved is still skipped).
    pub restart: bool,
}

/// Why a chunked copy stopped before its end, besides [`Outcome`].
#[derive(Debug, thiserror::Error)]
pub enum ChunkError {
    /// The run could not go on.
    #[error(transparent)]
    Run(#[from] RunError),
    /// A plan cannot be made (secret chat, no kind).
    #[error(transparent)]
    Plan(#[from] plan::PlanError),
    /// Telegram failed while reading a page or the destination.
    #[error(transparent)]
    Call(#[from] TransferError),
    /// The user stopped a count between two pages.
    #[error("the reading was stopped")]
    Stopped,
}

impl From<StoreError> for ChunkError {
    fn from(e: StoreError) -> Self {
        Self::Run(RunError::Store(e))
    }
}

/// What a chunked run did, with the biggest page held at once (the proof of bounded memory).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChunkStats {
    /// Pages read.
    pub pages: usize,
    /// The most messages held in memory at once (one page).
    pub max_resident: usize,
}

/// What a page-by-page walk is doing, told to a watcher so a long run is not silent.
#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    /// The newest messages of the destination are about to be read.
    Destination,
    /// So many of them are read.
    DestinationRead {
        /// Messages read so far.
        messages: usize,
    },
    /// Page `page` (from 1) is about to be read.
    Reading {
        /// The page.
        page: usize,
    },
    /// Page `page` was read and holds `messages` matches.
    Read {
        /// The page.
        page: usize,
        /// Matches in it.
        messages: usize,
    },
    /// An item was handled: the counters of the whole run so far.
    Progress(&'a Progress),
    /// A page was planned: what the whole run has left out so far.
    LeftOut(LeftOut),
}

/// Matches a run left out, by reason, counted as a run planned at once counts them: what an earlier run moved is
/// not a duplicate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// The same file or text as an earlier match of this run.
    pub duplicates: u64,
    /// Expired.
    pub expired: u64,
    /// Already in the destination.
    pub present: u64,
}

/// The left-out counts of a run, from its own matches alone.
#[derive(Default)]
struct Tally {
    matched: Dedupe,
    left_out: LeftOut,
}

impl Tally {
    /// Count one page and return the totals of the run so far.
    fn add(
        &mut self,
        job: &ChunkJob<'_>,
        page: &[Message],
        present: &Present,
    ) -> Result<LeftOut, plan::PlanError> {
        let counted = plan::build_skipping(
            job.source,
            page,
            &job.query.filter,
            &self.matched,
            job.copy_without_label,
            &plan::Limits::default(),
            present,
        )?;
        for m in counted.entries.iter().flat_map(|e| &e.items) {
            self.matched.insert(&m.unique_id);
        }
        self.left_out.duplicates += counted.skipped_duplicates;
        self.left_out.expired += counted.skipped_expired;
        self.left_out.present += counted.skipped_present;
        Ok(self.left_out)
    }
}

/// Passes the waits on and remembers whether Telegram asked for one.
struct Floods<'a> {
    inner: &'a mut dyn Sleeper,
    seen: bool,
}

impl Sleeper for Floods<'_> {
    fn sleep(&mut self, duration: Duration) {
        self.inner.sleep(duration);
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        self.seen |= matches!(notice.reason, RetryReason::FloodWait { .. });
        self.inner.retrying(notice);
    }

    fn cancelled(&self) -> bool {
        self.inner.cancelled()
    }

    fn flooded(&mut self, seconds: u32) {
        self.inner.flooded(seconds);
    }
}

/// A page cut for work: the messages to plan, and the cursor after them.
struct Chunk {
    messages: Vec<Message>,
    /// The cursor to save once these are handled; `None` when the search ended.
    cursor: Option<MessageId>,
    /// The id the next page is asked after (`None`: this was the last page).
    next: Option<MessageId>,
}

/// Read the page after `after` and cut it so no album is split: the trailing messages of an album that may go on in
/// the next page wait for it. A flood wait or a temporary failure is retried by the job's policy.
fn read_chunk(
    job: &ChunkJob<'_>,
    account: &mut dyn Account,
    sleeper: &mut dyn Sleeper,
    after: Option<MessageId>,
    size: usize,
) -> CallResult<Chunk> {
    let page = backoff::retry(&job.policy, sleeper, || {
        account.messages_page(job.source.id, job.query, after, size)
    })?;
    let MessagePage { mut messages, next } = page;
    let Some(next) = next else {
        let cursor = messages.last().map(|m| m.id).or(after);
        return Ok(Chunk {
            messages,
            cursor,
            next: None,
        });
    };
    if let Some(group) = messages.last().and_then(|m| m.grouped_id) {
        let keep = messages
            .iter()
            .rposition(|m| m.grouped_id != Some(group))
            .map_or(0, |at| at + 1);
        if keep > 0 {
            messages.truncate(keep);
        }
    }
    let last = messages.last().map_or(next, |m| m.id);
    Ok(Chunk {
        messages,
        cursor: Some(last),
        next: Some(last),
    })
}

/// How a run ends when the destination window was not read.
fn unread(error: TransferError) -> Result<(Outcome, Progress, ChunkStats), ChunkError> {
    let outcome = match error {
        TransferError::FloodWait { seconds } => Outcome::FloodWait { seconds },
        TransferError::Cancelled => Outcome::Interrupted,
        other => return Err(other.into()),
    };
    Ok((outcome, Progress::default(), ChunkStats::default()))
}

/// The destination window, counted on the way; `control` ends it.
fn read_present(
    job: &ChunkJob<'_>,
    account: &mut dyn Account,
    sleeper: &mut dyn Sleeper,
    control: &Control,
    watch: &mut dyn FnMut(Event<'_>),
) -> CallResult<Present> {
    backoff::retry(&job.policy, sleeper, || {
        present::read_watched(account, job.to, &mut |messages| {
            watch(Event::DestinationRead { messages });
            control.flow()
        })
    })
}

fn absorb(total: &mut Progress, part: &Progress) {
    total.total += part.total;
    total.done += part.done;
    total.forwarded += part.forwarded;
    total.reuploaded += part.reuploaded;
    total.failed += part.failed;
    total.albums += part.albums;
    total.already += part.already;
    total.bytes_done += part.bytes_done;
    total.bytes_run += part.bytes_run;
    for (sum, t) in total.kinds.iter_mut().zip(part.kinds) {
        sum.done += t.done;
        sum.total += t.total;
    }
    if part.last_failure.is_some() {
        total.last_failure = part.last_failure;
    }
    total.forward_restricted |= part.forward_restricted;
}

/// Remember that the walk of `chat` is done up to `after`.
fn save_cursor(
    store: &mut dyn ResumeStore,
    chat: ChatId,
    query: &str,
    after: MessageId,
) -> Result<(), ChunkError> {
    let mut current = store.load()?;
    current.cursor = Some(Cursor {
        chat,
        query: query.to_owned(),
        after,
    });
    store.save(&current)?;
    Ok(())
}

/// Copy the matches of `job.query` page by page. A page during which Telegram asked to wait is followed by one of half
/// the size. After each page the cursor is saved, so a stop, a flood wait or a
/// crash goes on from there and copies nothing twice. A page with a failed item does not move the cursor past itself:
/// the next run reads it again (what is moved is skipped by the state) and retries the failure.
///
/// # Errors
/// A state file or plan failure, a fatal Telegram error, or a destination chat that does not match the state.
pub fn run(
    job: &ChunkJob<'_>,
    account: &mut dyn Account,
    store: &mut dyn ResumeStore,
    sleeper: &mut dyn Sleeper,
    control: &Control,
    on_progress: &mut dyn FnMut(&Progress),
) -> Result<(Outcome, Progress, ChunkStats), ChunkError> {
    run_watched(job, account, store, sleeper, control, &mut |event| {
        if let Event::Progress(progress) = event {
            on_progress(progress);
        }
    })
}

/// [`run`], telling `watch` every step, not only the handled items.
///
/// # Errors
/// As [`run`].
pub fn run_watched(
    job: &ChunkJob<'_>,
    account: &mut dyn Account,
    store: &mut dyn ResumeStore,
    sleeper: &mut dyn Sleeper,
    control: &Control,
    watch: &mut dyn FnMut(Event<'_>),
) -> Result<(Outcome, Progress, ChunkStats), ChunkError> {
    let full = job.page_size.max(MIN_PAGE);
    let mut size = full;
    let key = job.query.key();
    let saved = store.load()?;
    let mut after = if job.restart {
        None
    } else {
        saved
            .cursor
            .as_ref()
            .filter(|c| c.chat == job.source.id && c.query == key)
            .map(|c| c.after)
    };
    let sleeper = &mut Floods {
        inner: sleeper,
        seen: false,
    };
    watch(Event::Destination);
    let present = match read_present(job, account, sleeper, control, watch) {
        Ok(present) => present,
        Err(error) => return unread(error),
    };
    let mut known: Dedupe = saved.copied;
    let mut tally = Tally::default();
    let mut total = Progress::default();
    let mut stats = ChunkStats::default();
    let mut pinned = false;
    loop {
        if control.stop_requested() {
            return Ok((Outcome::Interrupted, total, stats));
        }
        watch(Event::Reading {
            page: stats.pages + 1,
        });
        let chunk = match read_chunk(job, account, sleeper, after, size) {
            Ok(chunk) => chunk,
            // Too long to sit out: the cursor stays, the next run goes on from it.
            Err(TransferError::FloodWait { seconds }) => {
                return Ok((Outcome::FloodWait { seconds }, total, stats));
            }
            Err(TransferError::Cancelled) => return Ok((Outcome::Interrupted, total, stats)),
            Err(other) => return Err(other.into()),
        };
        stats.pages += 1;
        stats.max_resident = stats.max_resident.max(chunk.messages.len());
        watch(Event::Read {
            page: stats.pages,
            messages: chunk.messages.len(),
        });
        let plan = plan::build_skipping(
            job.source,
            &chunk.messages,
            &job.query.filter,
            &known,
            job.copy_without_label || total.forward_restricted,
            &plan::Limits::default(),
            &present,
        )?;
        watch(Event::LeftOut(tally.add(job, &chunk.messages, &present)?));
        // Kept here, not read back from the state file: a page's files count as seen for the pages after it.
        for m in plan.entries.iter().flat_map(|e| &e.items) {
            known.insert(&m.unique_id);
        }
        let mut base = total;
        base.chunk = stats.pages;
        let part_job = Job {
            plan: &plan,
            to: job.to,
            policy: job.policy,
            // The state grows with the run: a save per few dozen items would write it whole thousands of times.
            save_every: (size / 4).max(25),
        };
        let (outcome, part) =
            transfer::run(&part_job, account, store, sleeper, control, &mut |p| {
                let mut now = base;
                absorb(&mut now, p);
                now.file = p.file;
                watch(Event::Progress(&now));
            })?;
        absorb(&mut total, &part);
        total.chunk = stats.pages;
        if outcome != Outcome::Finished {
            return Ok((outcome, total, stats));
        }
        pinned |= part.failed > 0;
        if !pinned && let Some(reached) = chunk.cursor {
            save_cursor(store, job.source.id, &key, reached)?;
        }
        size = if std::mem::take(&mut sleeper.seen) {
            (size / 2).max(MIN_PAGE)
        } else {
            full
        };
        match chunk.next {
            Some(next) => after = Some(next),
            None => return Ok((Outcome::Finished, total, stats)),
        }
    }
}

/// What a dry run of a chunked copy found, page by page (nothing is sent, the cursor is not moved).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Survey {
    /// Messages that would move.
    pub messages: u64,
    /// Albums among them.
    pub albums: u64,
    /// Bytes.
    pub bytes: u64,
    /// Left out as duplicates.
    pub duplicates: u64,
    /// Left out as expired.
    pub expired: u64,
    /// Left out: already in the destination.
    pub present: u64,
    /// Pages and the biggest held at once.
    pub stats: ChunkStats,
}

/// Count what [`run`] would move, reading one page at a time.
///
/// # Errors
/// A plan or Telegram failure, or the state file.
pub fn survey(
    job: &ChunkJob<'_>,
    account: &mut dyn Account,
    store: &dyn ResumeStore,
    sleeper: &mut dyn Sleeper,
) -> Result<Survey, ChunkError> {
    survey_watched(job, account, store, sleeper, &Control::new(), &mut |_| {})
}

/// [`survey`], telling `watch` every page.
///
/// # Errors
/// As [`survey`].
pub fn survey_watched(
    job: &ChunkJob<'_>,
    account: &mut dyn Account,
    store: &dyn ResumeStore,
    sleeper: &mut dyn Sleeper,
    control: &Control,
    watch: &mut dyn FnMut(Event<'_>),
) -> Result<Survey, ChunkError> {
    let size = job.page_size.max(MIN_PAGE);
    let key = job.query.key();
    let state = store.load()?;
    let mut after = if job.restart {
        None
    } else {
        state
            .cursor
            .as_ref()
            .filter(|c| c.chat == job.source.id && c.query == key)
            .map(|c| c.after)
    };
    watch(Event::Destination);
    let present = match read_present(job, account, sleeper, control, watch) {
        Ok(present) => present,
        Err(TransferError::Cancelled) => return Err(ChunkError::Stopped),
        Err(other) => return Err(other.into()),
    };
    let mut known = state.copied;
    let mut out = Survey::default();
    loop {
        if sleeper.cancelled() || control.stop_requested() {
            return Err(ChunkError::Stopped);
        }
        watch(Event::Reading {
            page: out.stats.pages + 1,
        });
        let chunk = match read_chunk(job, account, sleeper, after, size) {
            Err(TransferError::Cancelled) => return Err(ChunkError::Stopped),
            chunk => chunk?,
        };
        out.stats.pages += 1;
        out.stats.max_resident = out.stats.max_resident.max(chunk.messages.len());
        watch(Event::Read {
            page: out.stats.pages,
            messages: chunk.messages.len(),
        });
        let plan = plan::build_skipping(
            job.source,
            &chunk.messages,
            &job.query.filter,
            &known,
            job.copy_without_label,
            &plan::Limits::default(),
            &present,
        )?;
        for entry in &plan.entries {
            for m in &entry.items {
                known.insert(&m.unique_id);
            }
        }
        out.messages += plan.messages();
        out.albums += plan.albums();
        out.bytes += plan.bytes;
        out.duplicates += plan.skipped_duplicates;
        out.expired += plan.skipped_expired;
        out.present += plan.skipped_present;
        match chunk.next {
            Some(next) => after = Some(next),
            None => return Ok(out),
        }
    }
}

#[cfg(test)]
#[path = "chunk_test.rs"]
mod tests;
