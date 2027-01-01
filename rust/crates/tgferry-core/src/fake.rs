//! In-memory Telegram: one [`Account`] with several chats and scripted failures. No network. Used by the tests, the
//! CLI's `--demo` and the app's demo mode.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::chat_ref::ChatRef;
use crate::chunk::{MessagePage, Query, page_after};
use crate::login::{Login, LoginStep};
use crate::model::{
    ALBUM_MAX, ChatId, ChatInfo, ChatKind, ContentKind, ContentStats, Message, MessageId, Reach,
    is_member,
};
use crate::overview::{ChatCounts, HistoryPage};
use crate::traits::{Account, CallResult, FileBytes, SendId, TransferError, page_of};
use crate::transfer::Control;

/// A fake login: any phone with 5 or more characters; code `00000` is wrong, code `22222` asks for the 2FA password,
/// which is `demo`; every other code logs in.
#[derive(Debug, Clone, Copy)]
pub struct DemoLogin {
    step: LoginStep,
}

impl Default for DemoLogin {
    fn default() -> Self {
        Self {
            step: LoginStep::NeedPhone,
        }
    }
}

impl Login for DemoLogin {
    fn request_code(&mut self, phone: &str) -> CallResult<LoginStep> {
        if phone.trim().chars().count() < 5 {
            return Err(TransferError::Fatal("PHONE_NUMBER_INVALID".to_owned()));
        }
        self.step = LoginStep::NeedCode;
        Ok(self.step)
    }

    fn submit_code(&mut self, code: &str) -> CallResult<LoginStep> {
        if self.step != LoginStep::NeedCode {
            return Err(TransferError::Fatal("no code was requested".to_owned()));
        }
        self.step = match code.trim() {
            "00000" => return Err(TransferError::Fatal("PHONE_CODE_INVALID".to_owned())),
            "22222" => LoginStep::NeedPassword,
            _ => LoginStep::Done,
        };
        Ok(self.step)
    }

    fn submit_password(&mut self, password: &str) -> CallResult<LoginStep> {
        if self.step != LoginStep::NeedPassword {
            return Err(TransferError::Fatal("no password was requested".to_owned()));
        }
        // omma:ignore rust-password-compare the offline demo fake documents "demo" as its 2FA password; no real account
        if password != "demo" {
            return Err(TransferError::Fatal("PASSWORD_HASH_INVALID".to_owned()));
        }
        self.step = LoginStep::Done;
        Ok(self.step)
    }

    fn step(&self) -> LoginStep {
        self.step
    }

    fn sign_out(&mut self) -> CallResult<()> {
        self.step = LoginStep::NeedPhone;
        Ok(())
    }
}

/// One send the account accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    /// A server-side forward.
    Forwarded {
        /// Source chat.
        from: ChatId,
        /// Messages.
        messages: Vec<MessageId>,
        /// Destination chat.
        to: ChatId,
    },
    /// A copy without the source label.
    Copied {
        /// Source chat of the message.
        chat: ChatId,
        /// Message id in the source chat.
        message: MessageId,
        /// Bytes sent.
        len: usize,
        /// Destination chat.
        to: ChatId,
    },
    /// An album sent as one unit, in the order given.
    Album {
        /// Destination chat.
        to: ChatId,
        /// The items, in order.
        items: Vec<AlbumItem>,
    },
}

/// One item of a sent album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumItem {
    /// Source chat of the message.
    pub chat: ChatId,
    /// Message id in the source chat.
    pub message: MessageId,
    /// Bytes sent.
    pub len: usize,
    /// The caption it carried.
    pub caption: Option<String>,
}

/// The size of one fake message of `kind`.
const fn size_of(kind: ContentKind) -> u64 {
    match kind {
        ContentKind::Photo => 1000,
        ContentKind::Video => 5000,
        ContentKind::Document => 2000,
        ContentKind::VoiceNote => 300,
        ContentKind::Audio => 3000,
        ContentKind::StickerGif => 100,
        ContentKind::Text
        | ContentKind::Link
        | ContentKind::PollOrLocation
        | ContentKind::Other => 0,
    }
}

/// A fake account: chats and messages in, sends recorded, failures scripted.
#[derive(Debug, Clone, Default)]
pub struct FakeAccount {
    /// Dialogs, listed with counts computed from `messages`.
    pub chats: Vec<ChatInfo>,
    /// Chats outside the dialogs (`member: false`), found only by the server search and by reference.
    pub strangers: Vec<ChatInfo>,
    /// Strangers the user named by `@username` (a person or a bot to write to): from then on members.
    pub named: BTreeSet<ChatId>,
    /// Messages per chat.
    pub messages: BTreeMap<ChatId, Vec<Message>>,
    /// Failures handed out by the next calls (one per call, front first), whatever the call.
    pub script: VecDeque<TransferError>,
    /// One flood wait of `.1` seconds, handed out by the first call after `.0` sends were accepted.
    pub flood_after: Option<(usize, u32)>,
    /// Failures handed out by the next [`Account::delete_messages`] calls only.
    pub delete_script: VecDeque<TransferError>,
    /// Failures handed out by the next [`Account::messages_page`] calls only.
    pub search_script: VecDeque<TransferError>,
    /// Failures handed out by the next [`Account::history_page`] calls only.
    pub history_script: VecDeque<TransferError>,
    /// Forwarding any of these messages fails: it cannot be copied.
    pub unforwardable: BTreeSet<MessageId>,
    /// Tell byte progress (half, then all) of each download and upload.
    pub report_bytes: bool,
    /// Ask this control to stop while a single copy's send is running: the user presses when it is too late.
    pub press_in_send: Option<Arc<Control>>,
    /// Accept this many of the next sends but lose the answer: the caller sees a temporary failure.
    pub lost_replies: usize,
    /// After a lost answer the connection is gone for this many calls.
    pub offline_after_loss: u32,
    /// The next forward of several messages delivers this many fewer (the last ones), then this is 0 again.
    pub drop_from_forwards: usize,
    /// The send ids seen so far: a repeated one delivers nothing, as on Telegram.
    pub seen: BTreeSet<SendId>,
    /// Sends the account accepted.
    pub sent: Vec<Sent>,
    /// Chats whose forward is refused (as `restrict saving content` does).
    pub forward_refused: BTreeSet<ChatId>,
    /// Deletions the account accepted, in order.
    pub deleted: Vec<(ChatId, Vec<MessageId>)>,
    /// Requests counted per call, so a test sees how often "Telegram" was asked.
    pub calls: Calls,
    /// History reads ([`Account::history_page`] and [`Account::messages`]), shared with every clone, so a test sees
    /// them while the fake sits inside an app.
    pub reads: Arc<AtomicUsize>,
    /// How long each [`Account::history_page`] takes (a slow chat for tests of a walk that runs a while).
    pub page_delay: Duration,
    /// How long each item of a counted read ([`Account::chats_watched`], [`Account::recent_messages_watched`]) takes,
    /// so a test sees the count grow and can stop it.
    pub count_delay: Duration,
}

/// How many times each listing call reached the fake account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Calls {
    /// [`Account::chats`]: the full dialog list.
    pub chats: usize,
    /// [`Account::recent_chats`]: one page of dialogs.
    pub recent: usize,
    /// [`Account::search_chats`]: one server search.
    pub search: usize,
    /// [`Account::resolve`].
    pub resolve: usize,
    /// [`Account::recent_messages`]: one bounded read of a chat's newest messages.
    pub recent_messages: usize,
    /// [`Account::messages`]: a whole history read (slow on a big chat).
    pub history: usize,
    /// [`Account::chat_counts`]: the counters of one chat.
    pub counts: usize,
    /// [`Account::history_page`]: one page of a walk.
    pub pages: usize,
    /// [`Account::messages_page`]: one page of a search (the chunked copy reads nothing else of the source).
    pub search_pages: usize,
}

impl FakeAccount {
    /// Add a chat whose messages are `kinds`, in order (ids `1..`, unique ids `<chat>-<n>`).
    pub fn add_chat_with(
        &mut self,
        id: ChatId,
        title: &str,
        kind: ChatKind,
        protected: bool,
        kinds: &[ContentKind],
    ) {
        let mut content = ContentStats::default();
        let mut items = Vec::new();
        for (n, k) in (1_i32..).zip(kinds) {
            let size = size_of(*k);
            content.add(*k, size);
            items.push(Message {
                chat: id,
                id: n,
                unique_id: format!("{id}-{n}"),
                kind: *k,
                size,
                expired: false,
                grouped_id: None,
                date: i64::from(n) * 60,
                caption: None,
                file_name: None,
            });
        }
        if protected {
            self.forward_refused.insert(id);
        }
        self.chats.push(ChatInfo {
            id,
            title: title.to_owned(),
            username: None,
            kind,
            protected,
            content,
            member: true,
            deleted: false,
            pinned: false,
        });
        self.messages.insert(id, items);
    }

    /// Pin chat `id` as Telegram does: marked, and listed after the chats pinned before it, ahead of all others.
    pub fn pin(&mut self, id: ChatId) {
        if let Some(at) = self.chats.iter().position(|c| c.id == id) {
            let mut chat = self.chats.remove(at);
            chat.pinned = true;
            let to = self.chats.iter().take_while(|c| c.pinned).count();
            self.chats.insert(to, chat);
        }
    }

    /// Append an album of `count` photos that share `group` to chat `id` (ids and dates continue the history), the
    /// `caption` on the first item as Telegram does when one caption is given.
    pub fn add_album(&mut self, id: ChatId, group: i64, count: usize, caption: Option<&str>) {
        let history = self.messages.entry(id).or_default();
        let last = history.last().map_or((0, 0), |m| (m.id, m.date));
        let size = size_of(ContentKind::Photo);
        for (n, step) in (1_i32..).zip(0..count) {
            history.push(Message {
                chat: id,
                id: last.0 + n,
                unique_id: format!("{id}-g{group}-{step}"),
                kind: ContentKind::Photo,
                size,
                expired: false,
                grouped_id: Some(group),
                date: last.1 + 60 * i64::from(n),
                caption: caption.filter(|_| step == 0).map(str::to_owned),
                file_name: None,
            });
        }
        if let Some(info) = self.chats.iter_mut().find(|c| c.id == id) {
            for _ in 0..count {
                info.content.add(ContentKind::Photo, size);
            }
        }
    }

    /// Add a chat the account is not in (a stranger, a public channel never joined) with `count` photos: the server
    /// search and a reference find it, the dialog lists do not.
    pub fn add_stranger(&mut self, id: ChatId, title: &str, kind: ChatKind, count: usize) {
        self.add_chat(id, title, kind, false, count);
        if let Some(mut chat) = self.chats.pop() {
            chat.member = false;
            self.strangers.push(chat);
        }
    }

    /// Add the private chat of a person whose account is deleted, with `count` photos: in the dialogs (a source), no
    /// name and no username, as Telegram sends it.
    pub fn add_deleted_person(&mut self, id: ChatId, count: usize) {
        self.add_chat(id, "", ChatKind::Private, false, count);
        if let Some(chat) = self.chats.last_mut() {
            chat.deleted = true;
        }
    }

    /// The dialogs, then the chats outside them.
    fn known(&self) -> Vec<ChatInfo> {
        self.chats.iter().chain(&self.strangers).cloned().collect()
    }

    /// Add a chat with `count` photos.
    pub fn add_chat(
        &mut self,
        id: ChatId,
        title: &str,
        kind: ChatKind,
        protected: bool,
        count: usize,
    ) {
        self.add_chat_with(id, title, kind, protected, &vec![ContentKind::Photo; count]);
    }

    /// A small demo account: an open group with mixed content, a private chat, a protected channel, a secret chat and
    /// an empty chat ("Archive") to move things into.
    #[must_use]
    pub fn demo() -> Self {
        use ContentKind::{
            Audio, Document, Link, Other, Photo, PollOrLocation, StickerGif, Text, Video, VoiceNote,
        };
        let mut a = Self::default();
        a.add_chat_with(
            1,
            "Family",
            ChatKind::Group,
            false,
            &[
                Text,
                Photo,
                Photo,
                Video,
                Text,
                Document,
                VoiceNote,
                StickerGif,
                Link,
                Photo,
                Audio,
                PollOrLocation,
            ],
        );
        a.add_chat_with(
            2,
            "Old friends",
            ChatKind::Private,
            false,
            &[Text, Text, Photo, Video, Other],
        );
        a.add_chat_with(
            3,
            "Protected channel",
            ChatKind::Channel,
            true,
            &[Photo, Video, Photo, Text, Document, Photo, Video],
        );
        a.add_chat(4, "Secret chat", ChatKind::Secret, false, 3);
        a.add_chat_with(5, "Archive", ChatKind::Group, false, &[]);
        a.chats[0].username = Some("family_group".to_owned());
        a.chats[4].username = Some("archive_chat".to_owned());
        a
    }

    fn scripted(&mut self) -> CallResult<()> {
        if let Some((_, seconds)) = self
            .flood_after
            .take_if(|(after, _)| self.sent.len() >= *after)
        {
            return Err(TransferError::FloodWait { seconds });
        }
        self.script.pop_front().map_or(Ok(()), Err)
    }

    /// Remember `sends`; whether any of them was seen before.
    fn repeated(&mut self, sends: &[SendId]) -> bool {
        let before = self.seen.len();
        self.seen.extend(sends);
        self.seen.len() < before + sends.len()
    }

    /// The answer to a send that was accepted.
    fn answer(&mut self) -> CallResult<()> {
        if self.lost_replies == 0 {
            return Ok(());
        }
        self.lost_replies -= 1;
        let lost = || TransferError::Transient("the answer was lost".to_owned());
        for _ in 0..self.offline_after_loss {
            self.script.push_back(lost());
        }
        Err(lost())
    }
}

impl Account for FakeAccount {
    fn chats(&mut self) -> CallResult<Vec<ChatInfo>> {
        self.calls.chats += 1;
        self.scripted()?;
        Ok(self.chats.clone())
    }

    fn chats_watched(
        &mut self,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<ChatInfo>> {
        let chats = self.chats()?;
        tell_counts(chats.len(), self.count_delay, watch)?;
        Ok(chats)
    }

    fn recent_messages_watched(
        &mut self,
        chat: ChatId,
        limit: usize,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<Message>> {
        let read = self.recent_messages(chat, limit)?;
        tell_counts(read.len(), self.count_delay, watch)?;
        Ok(read)
    }

    fn recent_chats(&mut self, limit: usize) -> CallResult<Vec<ChatInfo>> {
        self.calls.recent += 1;
        self.scripted()?;
        Ok(self.chats.iter().take(limit).cloned().collect())
    }

    fn search_chats(&mut self, query: &str, limit: usize) -> CallResult<Vec<ChatInfo>> {
        self.calls.search += 1;
        self.scripted()?;
        // As `contacts.search`: a deleted account has no name or username left to match, so it never comes back.
        Ok(crate::chat_ref::search(&self.known(), query)
            .into_iter()
            .filter(|c| !c.deleted)
            .take(limit)
            .cloned()
            .collect())
    }

    fn resolve(&mut self, reference: &str) -> CallResult<ChatInfo> {
        self.calls.resolve += 1;
        self.scripted()?;
        let parsed = crate::chat_ref::parse(reference).ok_or_else(|| {
            TransferError::Unsupported("not an id, a username or a t.me link".to_owned())
        })?;
        let mut chat = crate::chat_ref::find(&self.known(), &parsed)
            .cloned()
            .ok_or_else(|| TransferError::Unsupported("no such chat in this account".to_owned()))?;
        // As Telegram: a stranger group or channel says `left`; a person named by username is one to write to. The
        // fake's `member: false` on a person means a stranger (no contact), never a deleted account.
        let left = !chat.member && matches!(chat.kind, ChatKind::Group | ChatKind::Channel);
        let named = matches!(parsed, ChatRef::Username(_))
            && is_member(chat.kind, left, false, Reach::Named);
        if named || self.named.contains(&chat.id) {
            chat.member = true;
            self.named.insert(chat.id);
        }
        Ok(chat)
    }

    fn messages(&mut self, chat: ChatId) -> CallResult<Vec<Message>> {
        self.calls.history += 1;
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.scripted()?;
        Ok(self.messages.get(&chat).cloned().unwrap_or_default())
    }

    fn chat_counts(&mut self, chat: ChatId) -> CallResult<ChatCounts> {
        // As Telegram's counters: answered by the server, the history is not read (no `history` call counted).
        self.calls.counts += 1;
        self.scripted()?;
        let history = self.messages.get(&chat).map_or(&[][..], Vec::as_slice);
        Ok(ChatCounts::of_messages(history))
    }

    fn history_page(
        &mut self,
        chat: ChatId,
        before: Option<MessageId>,
        limit: usize,
    ) -> CallResult<HistoryPage> {
        self.calls.pages += 1;
        self.reads.fetch_add(1, Ordering::Relaxed);
        if !self.page_delay.is_zero() {
            std::thread::sleep(self.page_delay);
        }
        self.history_script.pop_front().map_or(Ok(()), Err)?;
        self.scripted()?;
        let history = self.messages.get(&chat).map_or(&[][..], Vec::as_slice);
        Ok(page_of(history, before, limit))
    }

    fn messages_page(
        &mut self,
        chat: ChatId,
        query: &Query,
        after: Option<MessageId>,
        limit: usize,
    ) -> CallResult<MessagePage> {
        self.calls.search_pages += 1;
        self.search_script.pop_front().map_or(Ok(()), Err)?;
        self.scripted()?;
        let history = self.messages.get(&chat).map_or(&[][..], Vec::as_slice);
        Ok(page_after(history, query, after, limit))
    }

    fn recent_messages(&mut self, chat: ChatId, limit: usize) -> CallResult<Vec<Message>> {
        self.calls.recent_messages += 1;
        self.scripted()?;
        let history = self.messages.get(&chat).map_or(&[][..], Vec::as_slice);
        let cut = history.len().saturating_sub(limit);
        Ok(history.get(cut..).unwrap_or_default().to_vec())
    }

    fn download(&mut self, message: &Message) -> CallResult<Vec<u8>> {
        self.scripted()?;
        if message.expired {
            return Err(TransferError::Expired);
        }
        Ok(vec![0; usize::try_from(message.size).unwrap_or(0)])
    }

    fn download_watched(
        &mut self,
        message: &Message,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<Vec<u8>> {
        let data = self.download(message)?;
        if self.report_bytes {
            tell_halves(false, message.size, watch)?;
        }
        Ok(data)
    }

    fn send_copy_watched(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<()> {
        if self.report_bytes {
            tell_halves(true, message.size, watch)?;
        }
        self.send_copy(message, data, send, to)
    }

    fn send_album_watched(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<()> {
        if self.report_bytes {
            for (message, _) in items {
                tell_halves(true, message.size, watch)?;
            }
        }
        self.send_album(items, sends, to)
    }

    fn forward(
        &mut self,
        from: ChatId,
        messages: &[MessageId],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()> {
        self.scripted()?;
        if messages.iter().any(|m| self.unforwardable.contains(m)) {
            return Err(TransferError::Unsupported("poll".into()));
        }
        if self.forward_refused.contains(&from) {
            return Err(TransferError::ForwardRestricted);
        }
        if self.repeated(sends) {
            return if sends.len() == 1 {
                Ok(())
            } else {
                Err(TransferError::Partial("sent before".to_owned()))
            };
        }
        let missing = if messages.len() > 1 {
            std::mem::take(&mut self.drop_from_forwards)
        } else {
            0
        };
        let arrived = messages.len().saturating_sub(missing);
        self.sent.push(Sent::Forwarded {
            from,
            messages: messages.iter().take(arrived).copied().collect(),
            to,
        });
        self.answer()?;
        if missing > 0 {
            return Err(TransferError::Partial(format!("{missing} missing")));
        }
        Ok(())
    }

    fn delete_messages(&mut self, chat: ChatId, messages: &[MessageId]) -> CallResult<()> {
        self.delete_script.pop_front().map_or(Ok(()), Err)?;
        self.scripted()?;
        let Some(history) = self.messages.get_mut(&chat) else {
            return Err(TransferError::Fatal(format!("unknown chat {chat}")));
        };
        history.retain(|m| !messages.contains(&m.id));
        let mut content = ContentStats::default();
        for m in history.iter() {
            content.add(m.kind, m.size);
        }
        if let Some(info) = self.chats.iter_mut().find(|c| c.id == chat) {
            info.content = content;
        }
        self.deleted.push((chat, messages.to_vec()));
        Ok(())
    }

    fn send_copy(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
    ) -> CallResult<()> {
        self.scripted()?;
        if let Some(control) = &self.press_in_send {
            control.request_stop();
        }
        if self.repeated(&[send]) {
            return Ok(());
        }
        self.sent.push(Sent::Copied {
            chat: message.chat,
            message: message.id,
            len: data.len(),
            to,
        });
        self.answer()
    }

    fn send_album(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()> {
        self.scripted()?;
        if items.len() < 2 || items.len() > ALBUM_MAX {
            return Err(TransferError::Unsupported(format!(
                "an album holds 2 to {ALBUM_MAX} items, not {}",
                items.len()
            )));
        }
        if self.repeated(sends) {
            return Ok(());
        }
        self.sent.push(Sent::Album {
            to,
            items: items
                .iter()
                .map(|(m, data)| AlbumItem {
                    chat: m.chat,
                    message: m.id,
                    len: data.len(),
                    caption: m.caption.clone(),
                })
                .collect(),
        });
        self.answer()
    }
}

/// Byte progress as a fake tells it; ends at the half the watcher breaks on.
fn tell_halves(
    upload: bool,
    total: u64,
    watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
) -> CallResult<()> {
    for done in [total / 2, total] {
        let now = FileBytes {
            upload,
            done,
            total,
        };
        if watch(now).is_break() {
            return Err(TransferError::Cancelled);
        }
    }
    Ok(())
}

/// A listing's count as a fake tells it: one by one.
fn tell_counts(
    count: usize,
    delay: Duration,
    watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
) -> CallResult<()> {
    for read in 1..=count {
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        if watch(read).is_break() {
            return Err(TransferError::Cancelled);
        }
    }
    Ok(())
}
