//! Spacing between Telegram calls, so a transfer meets fewer `FLOOD_WAIT`s. Telegram publishes no rate numbers for
//! user accounts, so the intervals are a judgement (docs/command-line.md says which). After a wait the interval doubles, up to a
//! cap; every [`CALM`] successes in a row take a fifth off it again, never below the default.

use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use crate::chunk::{MessagePage, Query};
use crate::model::{ChatId, ChatInfo, ContentFilter, ContentStats, Message, MessageId};
use crate::overview::{ChatCounts, HistoryPage, Peek};
use crate::traits::{Account, CallResult, FileBytes, SendId, TransferError};

/// Successes in a row after which an interval shrinks by a fifth.
pub const CALM: u32 = 20;

/// No interval grows beyond this.
pub const SLOWEST: Duration = Duration::from_secs(60);

/// The starting (and lowest) intervals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intervals {
    /// Between two page reads of a history.
    pub history: Duration,
    /// Between two forwards or sends.
    pub send: Duration,
}

impl Default for Intervals {
    fn default() -> Self {
        Self {
            history: Duration::from_secs(1),
            send: Duration::from_secs(3),
        }
    }
}

/// The adaptive interval of one kind of call.
#[derive(Debug, Clone, Copy)]
struct Lane {
    floor: Duration,
    interval: Duration,
    calm: u32,
    last: Option<Duration>,
}

impl Lane {
    const fn new(floor: Duration) -> Self {
        Self {
            floor,
            interval: floor,
            calm: 0,
            last: None,
        }
    }

    /// How long to wait at `now` before the next call.
    fn due(&self, now: Duration) -> Duration {
        self.last.map_or(Duration::ZERO, |last| {
            (last + self.interval).saturating_sub(now)
        })
    }

    fn done<T>(&mut self, result: &CallResult<T>, now: Duration) {
        self.last = Some(now);
        match result {
            Ok(_) => {
                self.calm += 1;
                if self.calm >= CALM {
                    self.calm = 0;
                    self.interval = (self.interval * 4 / 5).max(self.floor);
                }
            }
            Err(TransferError::FloodWait { .. }) => {
                self.calm = 0;
                self.interval = (self.interval * 2).min(SLOWEST);
            }
            Err(_) => self.calm = 0,
        }
    }
}

/// Time as the pacer sees it; the tests use a clock that only moves when slept on.
pub trait Clock {
    /// Time since the clock began.
    fn now(&mut self) -> Duration;
    /// Wait for `duration`.
    fn sleep(&mut self, duration: Duration);
}

/// The real clock.
#[derive(Debug, Clone, Copy)]
pub struct ThreadClock(Instant);

impl Default for ThreadClock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for ThreadClock {
    fn now(&mut self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// An [`Account`] whose history reads, forwards and sends are spaced out. Everything else goes straight through.
pub struct Paced<'a, C: Clock = ThreadClock> {
    inner: &'a mut dyn Account,
    clock: C,
    history: Lane,
    send: Lane,
}

impl<C: Clock> std::fmt::Debug for Paced<'_, C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Paced")
            .field("history", &self.history)
            .field("send", &self.send)
            .finish_non_exhaustive()
    }
}

impl<'a> Paced<'a> {
    /// `inner` paced on the real clock.
    pub fn new(inner: &'a mut dyn Account, intervals: Intervals) -> Self {
        Self::with_clock(inner, intervals, ThreadClock::default())
    }
}

/// Wait for the lane's turn, make the call, and tell the lane how it went.
fn paced<T, C: Clock>(
    lane: &mut Lane,
    clock: &mut C,
    call: impl FnOnce() -> CallResult<T>,
) -> CallResult<T> {
    let due = lane.due(clock.now());
    if !due.is_zero() {
        clock.sleep(due);
    }
    let result = call();
    lane.done(&result, clock.now());
    result
}

impl<'a, C: Clock> Paced<'a, C> {
    /// `inner` paced on `clock`.
    pub fn with_clock(inner: &'a mut dyn Account, intervals: Intervals, clock: C) -> Self {
        Self {
            inner,
            clock,
            history: Lane::new(intervals.history),
            send: Lane::new(intervals.send),
        }
    }
}

impl<C: Clock> Account for Paced<'_, C> {
    fn chats(&mut self) -> CallResult<Vec<ChatInfo>> {
        self.inner.chats()
    }

    fn recent_chats(&mut self, limit: usize) -> CallResult<Vec<ChatInfo>> {
        self.inner.recent_chats(limit)
    }

    fn search_chats(&mut self, query: &str, limit: usize) -> CallResult<Vec<ChatInfo>> {
        self.inner.search_chats(query, limit)
    }

    fn messages(&mut self, chat: ChatId) -> CallResult<Vec<Message>> {
        paced(&mut self.history, &mut self.clock, || {
            self.inner.messages(chat)
        })
    }

    fn messages_of(&mut self, chat: ChatId, filter: &ContentFilter) -> CallResult<Vec<Message>> {
        paced(&mut self.history, &mut self.clock, || {
            self.inner.messages_of(chat, filter)
        })
    }

    fn messages_page(
        &mut self,
        chat: ChatId,
        query: &Query,
        after: Option<MessageId>,
        limit: usize,
    ) -> CallResult<MessagePage> {
        paced(&mut self.history, &mut self.clock, || {
            self.inner.messages_page(chat, query, after, limit)
        })
    }

    fn recent_messages(&mut self, chat: ChatId, limit: usize) -> CallResult<Vec<Message>> {
        paced(&mut self.history, &mut self.clock, || {
            self.inner.recent_messages(chat, limit)
        })
    }

    fn chats_watched(
        &mut self,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<ChatInfo>> {
        self.inner.chats_watched(watch)
    }

    fn recent_messages_watched(
        &mut self,
        chat: ChatId,
        limit: usize,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<Message>> {
        paced(&mut self.history, &mut self.clock, || {
            self.inner.recent_messages_watched(chat, limit, watch)
        })
    }

    fn chat_content(&mut self, chat: ChatId) -> CallResult<ContentStats> {
        self.inner.chat_content(chat)
    }

    fn chat_counts(&mut self, chat: ChatId) -> CallResult<ChatCounts> {
        self.inner.chat_counts(chat)
    }

    fn peek(&mut self, chat: ChatId, limit: usize) -> CallResult<Vec<Peek>> {
        self.inner.peek(chat, limit)
    }

    fn history_page(
        &mut self,
        chat: ChatId,
        before: Option<MessageId>,
        limit: usize,
    ) -> CallResult<HistoryPage> {
        paced(&mut self.history, &mut self.clock, || {
            self.inner.history_page(chat, before, limit)
        })
    }

    fn resolve(&mut self, reference: &str) -> CallResult<ChatInfo> {
        self.inner.resolve(reference)
    }

    fn fresh_chat(&mut self, chat: ChatId) -> CallResult<ChatInfo> {
        self.inner.fresh_chat(chat)
    }

    fn delete_messages(&mut self, chat: ChatId, messages: &[MessageId]) -> CallResult<()> {
        self.inner.delete_messages(chat, messages)
    }

    fn download(&mut self, message: &Message) -> CallResult<Vec<u8>> {
        self.inner.download(message)
    }

    fn forward(
        &mut self,
        from: ChatId,
        messages: &[MessageId],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()> {
        paced(&mut self.send, &mut self.clock, || {
            self.inner.forward(from, messages, sends, to)
        })
    }

    fn send_copy(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
    ) -> CallResult<()> {
        paced(&mut self.send, &mut self.clock, || {
            self.inner.send_copy(message, data, send, to)
        })
    }

    fn send_album(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()> {
        paced(&mut self.send, &mut self.clock, || {
            self.inner.send_album(items, sends, to)
        })
    }

    fn download_watched(
        &mut self,
        message: &Message,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<Vec<u8>> {
        self.inner.download_watched(message, watch)
    }

    fn send_copy_watched(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<()> {
        paced(&mut self.send, &mut self.clock, || {
            self.inner.send_copy_watched(message, data, send, to, watch)
        })
    }

    fn send_album_watched(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<()> {
        paced(&mut self.send, &mut self.clock, || {
            self.inner.send_album_watched(items, sends, to, watch)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeAccount;

    #[derive(Default)]
    struct Manual {
        at: Duration,
        slept: Vec<u64>,
    }

    impl Clock for &mut Manual {
        fn now(&mut self) -> Duration {
            self.at
        }

        fn sleep(&mut self, duration: Duration) {
            self.at += duration;
            self.slept.push(duration.as_secs());
        }
    }

    #[test]
    fn sends_are_spaced_and_history_reads_have_their_own_interval() {
        let mut account = FakeAccount::demo();
        let mut clock = Manual::default();
        let mut paced = Paced::with_clock(&mut account, Intervals::default(), &mut clock);
        for send in 0..3 {
            paced.forward(1, &[1], &[send], 5).expect("forward");
        }
        for _ in 0..2 {
            paced.history_page(1, None, 100).expect("page");
        }
        assert_eq!(clock.slept, [3, 3, 1]);
    }

    #[test]
    fn time_already_spent_counts_toward_the_interval() {
        let mut lane = Lane::new(Duration::from_secs(3));
        lane.done(&Ok(()), Duration::from_secs(10));
        assert_eq!(lane.due(Duration::from_secs(12)), Duration::from_secs(1));
        assert_eq!(lane.due(Duration::from_secs(20)), Duration::ZERO);
    }

    #[test]
    fn a_flood_wait_doubles_the_interval_up_to_the_cap_and_calm_shrinks_it_to_the_floor() {
        let mut lane = Lane::new(Duration::from_secs(3));
        let flood: CallResult<()> = Err(TransferError::FloodWait { seconds: 5 });
        lane.done(&flood, Duration::ZERO);
        assert_eq!(lane.interval, Duration::from_secs(6));
        for _ in 0..8 {
            lane.done(&flood, Duration::ZERO);
        }
        assert_eq!(lane.interval, SLOWEST);
        for _ in 0..CALM {
            lane.done(&Ok(()), Duration::ZERO);
        }
        assert_eq!(lane.interval, Duration::from_secs(48));
        for _ in 0..CALM * 30 {
            lane.done(&Ok(()), Duration::ZERO);
        }
        assert_eq!(lane.interval, Duration::from_secs(3));
    }
}
