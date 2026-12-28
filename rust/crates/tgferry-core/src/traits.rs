//! What the transfer needs from Telegram, as traits. The real `MTProto` client and the test fakes both implement them.

use std::ops::ControlFlow;

use crate::chat_ref;
use crate::chunk::{MessagePage, Query, page_after};
use crate::model::{ChatId, ChatInfo, ContentFilter, ContentStats, Message, MessageId};
use crate::overview::{ChatCounts, HistoryPage, Peek};

/// A page of a history held in memory, oldest first: at most `limit` messages older than `before`, newest first, and
/// where the next page starts (none when the oldest message is in this page).
#[must_use]
pub fn page_of(history: &[Message], before: Option<MessageId>, limit: usize) -> HistoryPage {
    let end = before.map_or(history.len(), |id| history.partition_point(|m| m.id < id));
    let start = end.saturating_sub(limit);
    let messages: Vec<Message> = history
        .get(start..end)
        .unwrap_or_default()
        .iter()
        .rev()
        .cloned()
        .collect();
    let next = if start == 0 {
        None
    } else {
        messages.last().map(|m| m.id)
    };
    HistoryPage { messages, next }
}

/// Why one Telegram call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransferError {
    /// `FLOOD_WAIT_x`: Telegram asks to wait `seconds` before the next call.
    #[error("flood wait: {seconds} s")]
    FloodWait {
        /// Seconds Telegram asked for.
        seconds: u32,
    },
    /// The chat has "restrict saving content" on: forwarding is refused.
    #[error("forwarding is restricted in this chat")]
    ForwardRestricted,
    /// The media expired on the server.
    #[error("the media expired")]
    Expired,
    /// A network or server hiccup; worth retrying.
    #[error("temporary failure: {0}")]
    Transient(String),
    /// This message cannot be copied by download and re-send (a poll, a location, a contact): not retried, reported.
    #[error("cannot be copied: {0}")]
    Unsupported(String),
    /// Only a part of a group of messages arrived, or it is unknown which part. Never retried and never counted as
    /// moved: a second send would repeat what did arrive. The user looks at the destination.
    #[error("only a part arrived: {0}")]
    Partial(String),
    /// The user stopped the call: a watcher answered [`ControlFlow::Break`]. Nothing was sent; never retried.
    #[error("stopped on request")]
    Cancelled,
    /// Nothing to retry: bad session, banned, logic error.
    #[error("fatal: {0}")]
    Fatal(String),
}

/// How many of the newest messages of the destination chat a plan reads to skip what is already there. A bounded
/// window keeps a big destination from costing hundreds of requests; a file older than the window is not found, so it
/// is moved again (the same as before this check existed).
pub const DESTINATION_WINDOW: usize = 2000;

/// The id a client gives to one message it sends (Telegram's `random_id`). A retry passes the same one, so Telegram
/// refuses to deliver the message a second time. See [`crate::resume::send_id`].
pub type SendId = i64;

/// Result of one Telegram call.
pub type CallResult<T> = Result<T, TransferError>;

/// How far the bytes of the file being moved are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileBytes {
    /// Sending to the destination; `false` while fetching from the source.
    pub upload: bool,
    /// Bytes moved so far.
    pub done: u64,
    /// Bytes of the file (0 when unknown).
    pub total: u64,
}

/// The one logged-in account. Its chats are both the sources and the destinations of a transfer.
pub trait Account {
    /// Every dialog with its counts per content kind (dry run: reads message metadata, downloads nothing). On a big
    /// account this is many requests: the pickers use [`Account::recent_chats`] and [`Account::search_chats`].
    fn chats(&mut self) -> CallResult<Vec<ChatInfo>>;
    /// [`Account::chats`], telling `watch` how many chats are listed so far; [`ControlFlow::Break`] ends the
    /// listing with [`TransferError::Cancelled`]. A client that cannot count on the way tells the total at the end.
    fn chats_watched(
        &mut self,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<ChatInfo>> {
        let chats = self.chats()?;
        match watch(chats.len()) {
            ControlFlow::Continue(()) => Ok(chats),
            ControlFlow::Break(()) => Err(TransferError::Cancelled),
        }
    }
    /// The first `limit` dialogs in Telegram's order (pinned first, then the latest activity). The real client asks
    /// for one page; the default takes them from [`Account::chats`].
    fn recent_chats(&mut self, limit: usize) -> CallResult<Vec<ChatInfo>> {
        let mut chats = self.chats()?;
        chats.truncate(limit);
        Ok(chats)
    }
    /// At most `limit` chats whose title or username contains `query`, searched on the server (the real client: one
    /// `contacts.search` request, which also finds public chats outside the dialogs). The default searches
    /// [`Account::chats`] locally.
    fn search_chats(&mut self, query: &str, limit: usize) -> CallResult<Vec<ChatInfo>> {
        let chats = self.chats()?;
        Ok(chat_ref::search(&chats, query)
            .into_iter()
            .take(limit)
            .cloned()
            .collect())
    }
    /// All messages of one chat, oldest first.
    fn messages(&mut self, chat: ChatId) -> CallResult<Vec<Message>>;
    /// The messages of one chat whose kind `filter` allows, oldest first. A plan of a long chat needs only the ticked
    /// kinds: the real client may ask Telegram per kind (`messages.search` with the matching filter) instead of
    /// reading every page. The default reads the whole history and filters it here.
    fn messages_of(&mut self, chat: ChatId, filter: &ContentFilter) -> CallResult<Vec<Message>> {
        let mut all = self.messages(chat)?;
        all.retain(|m| filter.allows(m.kind));
        Ok(all)
    }
    /// One page of a search: at most `limit` messages of `chat` that `query` picks, oldest first, after the message
    /// `after` (from the start when `None`). A copy of a big chat reads its pages one by one and never lists the
    /// whole chat. The default reads the whole history and cuts the page here (slow on a big chat); a client that
    /// searches on the server overrides it.
    fn messages_page(
        &mut self,
        chat: ChatId,
        query: &Query,
        after: Option<MessageId>,
        limit: usize,
    ) -> CallResult<MessagePage> {
        let all = self.messages(chat)?;
        Ok(page_after(&all, query, after, limit))
    }
    /// The newest `limit` messages of one chat, oldest first: a bounded window onto a history, read to see what a
    /// destination already holds (see [`DESTINATION_WINDOW`]). The default takes the tail of [`Account::messages`]; the
    /// real client asks Telegram for just that many, newest first.
    fn recent_messages(&mut self, chat: ChatId, limit: usize) -> CallResult<Vec<Message>> {
        let mut all = self.messages(chat)?;
        let cut = all.len().saturating_sub(limit);
        all.drain(..cut);
        Ok(all)
    }
    /// [`Account::recent_messages`], telling `watch` how many are read so far; [`ControlFlow::Break`] ends the read
    /// with [`TransferError::Cancelled`].
    fn recent_messages_watched(
        &mut self,
        chat: ChatId,
        limit: usize,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<Message>> {
        let read = self.recent_messages(chat, limit)?;
        match watch(read.len()) {
            ControlFlow::Continue(()) => Ok(read),
            ControlFlow::Break(()) => Err(TransferError::Cancelled),
        }
    }
    /// Count and size per content kind of one chat. The default reads the whole history; a client whose
    /// [`Account::chats`] already carries counts may answer cheaper.
    fn chat_content(&mut self, chat: ChatId) -> CallResult<ContentStats> {
        let mut stats = ContentStats::default();
        for m in self.messages(chat)? {
            stats.add(m.kind, m.size);
        }
        Ok(stats)
    }
    /// Messages per content kind of one chat, without reading its history (the real client: Telegram's per-filter
    /// counters, two requests whatever the chat's size; no sizes). The default counts the history.
    fn chat_counts(&mut self, chat: ChatId) -> CallResult<ChatCounts> {
        Ok(ChatCounts::of_messages(&self.messages(chat)?))
    }
    /// The newest `limit` messages of one chat as the overview shows them, oldest first; nothing is downloaded. The
    /// default takes [`Account::recent_messages`] (no sender); the real client adds who sent each one.
    fn peek(&mut self, chat: ChatId, limit: usize) -> CallResult<Vec<Peek>> {
        Ok(self
            .recent_messages(chat, limit)?
            .iter()
            .map(Peek::of_message)
            .collect())
    }
    /// One page of a history, newest first: at most `limit` messages older than `before` (the newest ones when
    /// `None`). A walk with a time budget reads pages ([`crate::overview::read_within`]). The default cuts the page
    /// from [`Account::messages`]; the real client asks Telegram for that page only.
    fn history_page(
        &mut self,
        chat: ChatId,
        before: Option<MessageId>,
        limit: usize,
    ) -> CallResult<HistoryPage> {
        let all = self.messages(chat)?;
        Ok(page_of(&all, before, limit))
    }
    /// The chat a user-typed reference names (id, `@username`, `t.me` link): validated before a run. The default
    /// looks in [`Account::chats`]; a client may also resolve a public username that is not among the dialogs.
    fn resolve(&mut self, reference: &str) -> CallResult<ChatInfo> {
        let parsed = chat_ref::parse(reference).ok_or_else(|| {
            TransferError::Unsupported("not an id, a username or a t.me link".to_owned())
        })?;
        let chats = self.chats()?;
        chat_ref::find(&chats, &parsed)
            .cloned()
            .ok_or_else(|| TransferError::Unsupported("no such chat in this account".to_owned()))
    }
    /// The current row of a chat already seen (its kind, "restrict saving content" and membership may have changed
    /// since a picker showed it), asked before a transfer starts. The default resolves the id again; the real client
    /// asks Telegram for this one peer instead of answering from its cache.
    fn fresh_chat(&mut self, chat: ChatId) -> CallResult<ChatInfo> {
        self.resolve(&chat.to_string())
    }
    /// Delete messages of `chat` for good (both sides where Telegram allows). Cannot be undone; the caller asks the
    /// user first and passes only messages it verified in the destination.
    fn delete_messages(&mut self, chat: ChatId, messages: &[MessageId]) -> CallResult<()>;
    /// The file of one message (empty for a message without a file).
    fn download(&mut self, message: &Message) -> CallResult<Vec<u8>>;
    /// Forward `messages` of `from` to `to` on Telegram's servers, without downloading (the source label stays).
    /// `sends` holds one id per message, in the same order. `Ok` means that every message arrived;
    /// [`TransferError::Partial`] that some did not, or that this is unknown.
    ///
    /// The rule for this and the two sends below: an error may hide a delivery (the answer was lost on the way), so a
    /// retry passes the same `sends`, and an account that has seen them delivers nothing again.
    fn forward(
        &mut self,
        from: ChatId,
        messages: &[MessageId],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()>;
    /// Send one message as a copy (text, or the downloaded file) to `to`, without the source label. An already seen
    /// `send` is a success: the message arrived earlier.
    fn send_copy(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
    ) -> CallResult<()>;
    /// Send the `items` (a message and its downloaded file each, in the original order, 2 to
    /// [`crate::model::ALBUM_MAX`]) to `to` as one album, each caption on the item it came from, with one id of
    /// `sends` per item. Telegram takes the album whole or refuses it, so already seen `sends` are a success.
    fn send_album(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()>;
    /// [`Account::download`], telling `watch` how far it is. A client without byte progress says nothing. When
    /// `watch` answers [`ControlFlow::Break`] the download ends with [`TransferError::Cancelled`].
    fn download_watched(
        &mut self,
        message: &Message,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<Vec<u8>> {
        let _ = watch;
        self.download(message)
    }
    /// [`Account::send_copy`], telling `watch` how far the upload is. [`ControlFlow::Break`] ends the call with
    /// [`TransferError::Cancelled`] and nothing sent; once the final send has started, `watch` is not asked again.
    fn send_copy_watched(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<()> {
        let _ = watch;
        self.send_copy(message, data, send, to)
    }
    /// [`Account::send_album`], telling `watch` how far the upload of each file is.
    fn send_album_watched(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<()> {
        let _ = watch;
        self.send_album(items, sends, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeAccount;
    use crate::model::{ContentFilter, ContentKind};

    #[test]
    fn the_default_resolve_finds_an_id_or_a_username_among_the_chats() {
        let mut account = FakeAccount::demo();
        assert_eq!(account.resolve("t.me/archive_chat").map(|c| c.id), Ok(5));
        assert_eq!(
            account.resolve("3").map(|c| c.title),
            Ok("Protected channel".to_owned())
        );
        assert!(matches!(
            account.resolve("@nobody_here"),
            Err(TransferError::Unsupported(_))
        ));
        assert!(matches!(
            account.resolve("two words"),
            Err(TransferError::Unsupported(_))
        ));
    }

    #[test]
    fn messages_of_returns_only_the_allowed_kinds() {
        let mut account = FakeAccount::demo();
        let chat = account.chats().expect("chats")[0].id;
        let only = ContentFilter::only([ContentKind::Photo]);
        let got = account.messages_of(chat, &only).expect("messages");
        assert!(got.iter().all(|m| m.kind == ContentKind::Photo));
        let all = account.messages(chat).expect("all");
        let photos = all.iter().filter(|m| m.kind == ContentKind::Photo).count();
        assert_eq!(got.len(), photos);
    }

    #[test]
    fn the_default_chat_content_sums_the_history_per_kind() {
        let mut account = FakeAccount::demo();
        let chats = account.chats().expect("chats");
        for chat in &chats {
            let counted = account.chat_content(chat.id).expect("content");
            // No chat field in the message: CodeQL reads it as account data written to a log.
            assert_eq!(counted.total(), chat.content.total());
            for kind in ContentKind::ALL {
                assert_eq!(counted.get(kind).count, chat.content.get(kind).count);
            }
        }
    }
}
