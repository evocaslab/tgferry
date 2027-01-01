//! The real Telegram client over `MTProto` (the `grammers` crates 0.12). Feature `mtproto`, off by default.
//!
//! STATUS: written against the grammers 0.12 documentation and compiled, never run against the real network (the
//! repo rule: that happens once, on the maintainer's own account, see the README). It implements [`Login`] and
//! [`Account`] on [`MtprotoAccount`]:
//!
//! - **Login**: phone, code and the optional 2FA password map to [`Login`]; the session is a SQLite file at the path
//!   given to [`MtprotoAccount::connect`] (the data folder), created `0600` by [`crate::session_store`]. A saved
//!   authorized session logs in again without a code.
//! - **Pickers**: one `messages.getDialogs` page for the recent chats, one `contacts.search` per query, one
//!   `contacts.resolveUsername` per typed username ([`crate::search`] caches them); none of them lists every dialog.
//! - **Chats**: `iter_dialogs`, with the title, the kind and the "restrict saving content" flag. Counts per content
//!   kind are **on demand**, for one chat at a time: [`Account::chat_counts`] asks the total (a one-message
//!   `getHistory`) and every per-kind counter in one `messages.getSearchCounters` (close, not exact: no sizes, text is
//!   the rest), and [`Account::peek`] reads the newest few messages; neither walks the history. Exact counts and sizes
//!   need the history ([`Account::chat_content`], [`Account::history_page`] page by page within a time budget).
//! - **History**: `iter_messages` oldest first, one [`Message`] per message; service messages are skipped. The
//!   dedupe key is the document or photo id (the same file forwarded keeps its id), a per-message id for text.
//! - **Paged search**: [`Account::messages_page`] is one `messages.search` (or `getHistory` when the query narrows
//!   nothing) of at most 100 messages, whatever page size is asked.
//! - **Destination window**: [`Account::recent_messages`] reads only the newest `limit` messages of the destination
//!   (`iter_messages` newest first, stopped by `limit`; the plan asks for [`crate::traits::DESTINATION_WINDOW`]), so a
//!   plan can skip files that are already there.
//! - **Forward**: server side, up to 100 ids per call; `CHAT_FORWARDS_RESTRICTED` becomes
//!   [`TransferError::ForwardRestricted`], which makes the transfer fall back to download and re-send.
//! - **Sent once**: every forward and send carries the ids the caller chose (`send.rs`); a retry repeats them, and
//!   Telegram's `RANDOM_ID_DUPLICATE` says that the message arrived earlier. Never tried on a real account; how long
//!   Telegram remembers an id is not documented.
//! - **Copy fallback**: the message is fetched again (fresh file reference), downloaded into memory, uploaded and sent
//!   with its caption and formatting, without the source label. Polls, locations, contacts and dice cannot be copied
//!   ([`TransferError::Unsupported`]); a GIF or sticker arrives as a plain file.
//! - **Errors**: [`crate::telegram_map`] (tested without the network).
//!
//! Known limits: a file is held in memory while it is copied (the [`Account`] trait carries bytes); the secret chats
//! are not reachable by any other client and never listed.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::Cursor;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use grammers_client::client::{LoginToken, PasswordToken};
use grammers_client::media::{Attribute, Media, Uploaded};
use grammers_client::message::Message as TgMessage;
use grammers_client::peer::{Dialog, Peer};
use grammers_client::session::Session as _;
use grammers_client::session::storages::SqliteSession;
use grammers_client::session::types::{PeerId, PeerRef};
use grammers_client::tl;
use grammers_client::{Client, InvocationError, SenderPool, SignInError};
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;

use crate::chat_ref::{self, ChatRef};
use crate::chunk::{MessagePage, Query};
use crate::config::Credentials;
use crate::login::{Login, LoginStep};
use crate::model::{
    ChatId, ChatInfo, ChatKind, ContentKind, ContentStats, Message, MessageId, Reach, is_member,
};
use crate::overview::{self, ChatCounts, HistoryPage, Peek};
use crate::pace::Intervals;
use crate::session_store;
use crate::telegram_map::{self, DocFacts, MediaClass};
use crate::traits::{Account, CallResult, FileBytes, SendId, TransferError};

mod search;
mod send;

/// Messages in one history request of the library.
const HISTORY_PAGE: usize = 100;

/// Telegram forwards at most this many messages in one call.
const FORWARD_BATCH: usize = 100;

/// Telegram's per-filter counters and the content kind each one counts. They do not match the kinds one to one:
/// stickers have no counter (the GIF one is used), a link counter counts texts with a URL, voice and round video
/// share one; text is what is left of the total ([`ChatCounts::from_counters`]).
fn counted_filters() -> [(ContentKind, tl::enums::MessagesFilter); 9] {
    use tl::enums::MessagesFilter as F;
    [
        (ContentKind::Photo, F::InputMessagesFilterPhotos),
        (ContentKind::Video, F::InputMessagesFilterVideo),
        (ContentKind::Document, F::InputMessagesFilterDocument),
        (ContentKind::VoiceNote, F::InputMessagesFilterRoundVoice),
        (ContentKind::Audio, F::InputMessagesFilterMusic),
        (ContentKind::StickerGif, F::InputMessagesFilterGif),
        (ContentKind::Link, F::InputMessagesFilterUrl),
        (ContentKind::PollOrLocation, F::InputMessagesFilterPoll),
        (ContentKind::PollOrLocation, F::InputMessagesFilterGeo),
    ]
}

/// The one `messages.getSearchCounters` request that counts every kind of [`counted_filters`] in `peer`.
fn counters_request(peer: tl::enums::InputPeer) -> tl::functions::messages::GetSearchCounters {
    tl::functions::messages::GetSearchCounters {
        peer,
        saved_peer_id: None,
        top_msg_id: None,
        filters: counted_filters().into_iter().map(|(_, f)| f).collect(),
    }
}

/// The counts from the chat's `total` and the counters Telegram answered (matched by filter; one it left out counts 0).
fn counts_of(total: usize, counters: &[tl::enums::messages::SearchCounter]) -> ChatCounts {
    let counted: Vec<(ContentKind, u64)> = counted_filters()
        .into_iter()
        .map(|(kind, filter)| {
            let n = counters
                .iter()
                .map(|tl::enums::messages::SearchCounter::Counter(c)| c)
                .find(|c| c.filter == filter)
                .map_or(0, |c| u64::try_from(c.count).unwrap_or(0));
            (kind, n)
        })
        .collect();
    ChatCounts::from_counters(u64::try_from(total).unwrap_or(u64::MAX), &counted)
}

fn map_error(e: &InvocationError) -> TransferError {
    match e {
        InvocationError::Rpc(r) => telegram_map::rpc_error(r.code, &r.name, r.value),
        InvocationError::Session(_) | InvocationError::InvalidDc => {
            TransferError::Fatal(e.to_string())
        }
        _ => TransferError::Transient(e.to_string()),
    }
}

fn map_login_error(e: &InvocationError) -> TransferError {
    match e {
        InvocationError::Rpc(r) => telegram_map::login_rpc_error(&r.name, r.value),
        _ => map_error(e),
    }
}

fn fatal(what: &str, e: &impl fmt::Display) -> TransferError {
    TransferError::Fatal(format!("{what}: {e}"))
}

/// What a copy needs besides the bytes, taken from the message when its history was read.
#[derive(Debug, Clone, Default)]
struct CopyInfo {
    text: String,
    entities: Option<Vec<tl::enums::MessageEntity>>,
    name: Option<String>,
    mime: Option<String>,
    video: Option<(f64, i32, i32)>,
    audio: Option<(i32, Option<String>, Option<String>)>,
    facts: DocFacts,
}

/// The facts of one document: its attribute flags, name, mime type and the numbers a re-send repeats.
fn document_info(d: &tl::types::Document) -> CopyInfo {
    let mut info = CopyInfo {
        mime: Some(d.mime_type.clone()),
        ..CopyInfo::default()
    };
    for attribute in &d.attributes {
        match attribute {
            tl::enums::DocumentAttribute::Sticker(_) => info.facts.sticker = true,
            tl::enums::DocumentAttribute::Animated => info.facts.animated = true,
            tl::enums::DocumentAttribute::Video(v) => {
                info.facts.video = true;
                info.facts.round = v.round_message;
                info.video = Some((v.duration, v.w, v.h));
            }
            tl::enums::DocumentAttribute::Audio(a) => {
                info.facts.audio = true;
                info.facts.voice = a.voice;
                info.audio = Some((a.duration, a.title.clone(), a.performer.clone()));
            }
            tl::enums::DocumentAttribute::Filename(f) => info.name = Some(f.file_name.clone()),
            tl::enums::DocumentAttribute::ImageSize(_)
            | tl::enums::DocumentAttribute::HasStickers
            | tl::enums::DocumentAttribute::CustomEmoji(_) => {}
        }
    }
    info
}

/// The file inside a document media, when it is not empty.
fn live_document(d: &grammers_client::media::Document) -> Option<&tl::types::Document> {
    match d.raw.document.as_ref()? {
        tl::enums::Document::Document(doc) => Some(doc),
        tl::enums::Document::Empty(_) => None,
    }
}

/// Everything the core needs to know about one message, plus what a copy needs later.
fn describe(chat: ChatId, m: &TgMessage) -> (Message, CopyInfo) {
    describe_parts(
        chat,
        Parts {
            id: m.id(),
            text: m.text(),
            entities: m.fmt_entities(),
            media: m.media(),
            grouped_id: m.grouped_id(),
            date: m.date().as_second(),
        },
    )
}

/// What [`describe_parts`] reads, taken from a client message or from a raw answer.
struct Parts<'a> {
    id: MessageId,
    text: &'a str,
    entities: Option<&'a Vec<tl::enums::MessageEntity>>,
    media: Option<Media>,
    grouped_id: Option<i64>,
    date: i64,
}

/// A raw answered message: its id, and what the core needs unless it is a service or an empty message.
fn describe_raw(
    chat: ChatId,
    raw: &tl::enums::Message,
) -> (MessageId, Option<(Message, CopyInfo)>) {
    let described = match raw {
        tl::enums::Message::Message(m) => Some(describe_parts(
            chat,
            Parts {
                id: m.id,
                text: &m.message,
                entities: m.entities.as_ref(),
                media: m.media.clone().and_then(Media::from_raw),
                grouped_id: m.grouped_id,
                date: i64::from(m.date),
            },
        )),
        tl::enums::Message::Service(_) | tl::enums::Message::Empty(_) => None,
    };
    (raw.id(), described)
}

/// The messages of an answer to `messages.search` or `messages.getHistory`.
fn answered(answer: tl::enums::messages::Messages) -> CallResult<Vec<tl::enums::Message>> {
    use tl::enums::messages::Messages;
    match answer {
        Messages::Messages(m) => Ok(m.messages),
        Messages::Slice(m) => Ok(m.messages),
        Messages::ChannelMessages(m) => Ok(m.messages),
        // Only sent for a non-zero hash, which is never asked.
        Messages::NotModified(_) => Err(TransferError::Fatal(
            "unexpected \"not modified\" answer".to_owned(),
        )),
    }
}

fn describe_parts(chat: ChatId, m: Parts<'_>) -> (Message, CopyInfo) {
    let mut info = CopyInfo {
        text: m.text.to_owned(),
        entities: m.entities.cloned(),
        ..CopyInfo::default()
    };
    let own_id = format!("msg:{chat}:{}", m.id);
    let (class, unique_id, size, expired) = match m.media {
        None => (None, own_id, 0, false),
        Some(Media::Photo(p)) => {
            let live = matches!(p.raw.photo, Some(tl::enums::Photo::Photo(_)));
            let id = if live {
                format!("photo:{}", p.id())
            } else {
                own_id
            };
            let size = p.size().map_or(0, |s| s as u64);
            (
                Some(MediaClass::Photo),
                id,
                size,
                !live || p.ttl_seconds().is_some(),
            )
        }
        Some(Media::Document(d)) => document_media(&d, false, &mut info, own_id),
        Some(Media::Sticker(s)) => document_media(&s.document, true, &mut info, own_id),
        Some(Media::WebPage(_)) => (Some(MediaClass::WebPage), own_id, 0, false),
        Some(Media::Poll(_)) => (Some(MediaClass::Poll), own_id, 0, false),
        Some(Media::Geo(_) | Media::Venue(_) | Media::GeoLive(_)) => {
            (Some(MediaClass::Location), own_id, 0, false)
        }
        Some(_) => (Some(MediaClass::Other), own_id, 0, false),
    };
    let message = Message {
        chat,
        id: m.id,
        unique_id,
        kind: telegram_map::content_kind(class),
        size,
        expired,
        grouped_id: m.grouped_id,
        date: m.date,
        caption: (!m.text.is_empty()).then(|| m.text.to_owned()),
        file_name: info.name.clone(),
    };
    (message, info)
}

/// Class, unique id, size and expiry of a document media; fills the document facts of `info`.
fn document_media(
    d: &grammers_client::media::Document,
    sticker: bool,
    info: &mut CopyInfo,
    own_id: String,
) -> (Option<MediaClass>, String, u64, bool) {
    let ttl = d.raw.ttl_seconds.is_some();
    let Some(doc) = live_document(d) else {
        return (
            Some(MediaClass::Document(DocFacts::default())),
            own_id,
            0,
            true,
        );
    };
    let facts = document_info(doc);
    info.facts = DocFacts {
        sticker: facts.facts.sticker || sticker,
        ..facts.facts
    };
    info.name = facts.name;
    info.mime = facts.mime;
    info.video = facts.video;
    info.audio = facts.audio;
    let size = u64::try_from(doc.size).unwrap_or(0);
    (
        Some(MediaClass::Document(info.facts)),
        format!("doc:{}", doc.id),
        size,
        ttl,
    )
}

fn chat_kind(peer: &Peer) -> ChatKind {
    match peer {
        Peer::User(_) => ChatKind::Private,
        Peer::Group(_) => ChatKind::Group,
        Peer::Channel(_) | Peer::Community(_) => ChatKind::Channel,
    }
}

/// The listing row of one peer (counts are filled on demand). `member`: the account is in this chat.
fn chat_info(id: ChatId, peer: &Peer, member: bool) -> ChatInfo {
    let deleted = is_deleted(peer);
    let name = peer.name().unwrap_or_default().trim();
    // A deleted account comes without a name: show the one Telegram's apps show, so a list and a report name it.
    let title = if deleted && name.is_empty() {
        DELETED_TITLE
    } else {
        name
    };
    ChatInfo {
        id,
        title: title.to_owned(),
        username: peer.username().map(str::to_owned),
        kind: chat_kind(peer),
        protected: is_protected(peer),
        content: ContentStats::default(),
        member,
        deleted,
        pinned: false,
    }
}

/// Telegram's pin of a dialog in the main list (`dialog.pinned`). The dialog list holds the archived chats too
/// (folder 1), whose pins are the archive's own: they do not count. Pins inside a chat folder (a filter) are not read.
fn main_list_pinned(dialog: &tl::enums::Dialog) -> bool {
    matches!(dialog, tl::enums::Dialog::Dialog(d) if d.pinned && d.folder_id != Some(ARCHIVE_FOLDER))
}

/// Telegram's folder id of the archive.
const ARCHIVE_FOLDER: i32 = 1;

/// The reference and row of one listed dialog, its pin included.
async fn dialog_row(dialog: &Dialog) -> CallResult<Option<(PeerRef, ChatInfo)>> {
    let peer = dialog.peer();
    let row = row_of(peer, peer_member(peer, Reach::Mine)).await?;
    Ok(row.map(|(reference, info)| {
        let pinned = main_list_pinned(&dialog.raw);
        (reference, ChatInfo { pinned, ..info })
    }))
}

/// The title of a deleted account, as Telegram's apps show it.
const DELETED_TITLE: &str = "Deleted Account";

/// A person whose account is deleted: a source still, never a destination.
fn is_deleted(peer: &Peer) -> bool {
    matches!(peer, Peer::User(u) if matches!(&u.raw, tl::enums::User::User(u) if u.deleted))
}

/// A broadcast channel grammers built from a `channelForbidden`: it has no such variant, so it fills a `channel` with
/// `left: false`, `date: 0` and an empty photo. A real channel always carries the date the account joined it.
fn forbidden_channel(c: &tl::types::Channel) -> bool {
    !c.min && c.date == 0 && matches!(c.photo, tl::enums::ChatPhoto::Empty)
}

/// The same for a community grammers built from a `communityForbidden`.
fn forbidden_community(c: &tl::types::Community) -> bool {
    !c.min && c.date == 0 && matches!(c.photo, tl::enums::ChatPhoto::Empty)
}

/// The `(left, known)` flags of a peer for [`is_member`]: a group or channel left, forbidden (removed, banned),
/// deactivated or gone, and an empty user, are `left`; a person who is the account or a contact is `known`. A deleted
/// account is neither (its history stays readable; [`is_deleted`] keeps it from being a destination).
fn peer_flags(peer: &Peer) -> (bool, bool) {
    match peer {
        Peer::User(u) => match &u.raw {
            tl::enums::User::User(u) => (false, !u.deleted && (u.is_self || u.contact)),
            tl::enums::User::Empty(_) => (true, false),
        },
        Peer::Group(g) => match &g.raw {
            tl::enums::Chat::Chat(c) => (c.left || c.deactivated, false),
            tl::enums::Chat::Channel(c) => (c.left || forbidden_channel(c), false),
            tl::enums::Chat::Community(c) => (c.left || forbidden_community(c), false),
            // `chatForbidden`, `channelForbidden`, `communityForbidden`, `chatEmpty`: removed or gone.
            tl::enums::Chat::Forbidden(_)
            | tl::enums::Chat::ChannelForbidden(_)
            | tl::enums::Chat::CommunityForbidden(_)
            | tl::enums::Chat::Empty(_) => (true, false),
        },
        Peer::Channel(c) => (c.raw.left || forbidden_channel(&c.raw), false),
        Peer::Community(c) => (c.raw.left || forbidden_community(&c.raw), false),
    }
}

/// Whether the account may use `peer`, found by `reach` ([`is_member`] over [`peer_flags`]).
fn peer_member(peer: &Peer, reach: Reach) -> bool {
    let (left, known) = peer_flags(peer);
    is_member(chat_kind(peer), left, known, reach)
}

/// How a person in a search answer was found: the account's own part (`my_results`) or the global one.
fn search_reach(mine: &HashSet<PeerId>, peer: PeerId) -> Reach {
    if mine.contains(&peer) {
        Reach::Mine
    } else {
        Reach::Global
    }
}

/// A global search result never takes back a membership the dialogs or a named lookup showed.
fn keep_membership<'a>(
    rows: impl IntoIterator<Item = &'a mut ChatInfo>,
    known: &HashMap<ChatId, ChatInfo>,
) {
    for info in rows {
        if !info.member && known.get(&info.id).is_some_and(|c| c.member) {
            info.member = true;
        }
    }
}

/// How a start check asks again about a chat: one from the dialogs or named (or never seen) stays a person to write
/// to; a stranger from the global search stays one unless it is now a contact.
fn fresh_reach(known: Option<&ChatInfo>) -> Reach {
    if known.is_none_or(|c| c.member) {
        Reach::Named
    } else {
        Reach::Global
    }
}

/// The reference and the row of one peer; `None` for a peer that is no chat or cannot be addressed.
async fn row_of(peer: &Peer, member: bool) -> CallResult<Option<(PeerRef, ChatInfo)>> {
    let Some(id) = peer.id().bot_api_dialog_id() else {
        return Ok(None);
    };
    let reference = peer
        .to_ref()
        .await
        .map_err(|e| TransferError::Transient(e.to_string()))?;
    Ok(reference.map(|r| (r, chat_info(id, peer, member))))
}

/// "Restrict saving content" is on for this chat.
fn is_protected(peer: &Peer) -> bool {
    match peer {
        Peer::Channel(c) => c.raw.noforwards,
        Peer::Group(g) => match &g.raw {
            tl::enums::Chat::Chat(c) => c.noforwards,
            tl::enums::Chat::Channel(c) => c.noforwards,
            _ => false,
        },
        Peer::User(_) | Peer::Community(_) => false,
    }
}

/// One logged-in (or logging-in) account on a background `MTProto` connection.
///
/// Every trait call blocks the calling thread until Telegram answers; call it from a worker thread, never from an
/// async task.
pub struct MtprotoAccount {
    credentials: Credentials,
    session_file: PathBuf,
    step: LoginStep,
    client: Client,
    /// The same session the client uses: it knows the access hash of the people seen.
    session: Arc<SqliteSession>,
    runner: JoinHandle<()>,
    login_token: Option<LoginToken>,
    password_token: Option<PasswordToken>,
    peers: HashMap<ChatId, PeerRef>,
    /// The rows of the chats listed, searched or resolved so far.
    infos: HashMap<ChatId, ChatInfo>,
    copy_info: HashMap<(ChatId, MessageId), CopyInfo>,
    // Last: dropped after the client and the runner task.
    runtime: Runtime,
}

impl fmt::Debug for MtprotoAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MtprotoAccount")
            .field("api_id", &self.credentials.api_id)
            .field("session_file", &self.session_file)
            .field("step", &self.step)
            .finish_non_exhaustive()
    }
}

impl Drop for MtprotoAccount {
    fn drop(&mut self) {
        self.client.disconnect();
        self.runner.abort();
    }
}

impl MtprotoAccount {
    /// Open the saved session in `session_file` (created private when missing) and connect. The step is
    /// [`LoginStep::Done`] when that session is still authorized, otherwise [`LoginStep::NeedPhone`].
    ///
    /// Opens a connection to Telegram's servers: never call it from a test.
    pub fn connect(credentials: Credentials, session_file: PathBuf) -> CallResult<Self> {
        session_store::prepare(&session_file).map_err(|e| fatal("session file", &e))?;
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|e| fatal("async runtime", &e))?;
        let (client, runner, session) = runtime.block_on(async {
            let session = Arc::new(
                SqliteSession::open(&session_file)
                    .await
                    .map_err(|e| fatal("session", &e))?,
            );
            let SenderPool { runner, handle, .. } =
                SenderPool::new(Arc::clone(&session), credentials.api_id);
            let client = Client::new(handle);
            let runner = tokio::spawn(runner.run());
            Ok::<_, TransferError>((client, runner, session))
        })?;
        let authorized = runtime
            .block_on(client.is_authorized())
            .map_err(|e| map_error(&e))?;
        Ok(Self {
            credentials,
            session_file,
            step: if authorized {
                LoginStep::Done
            } else {
                LoginStep::NeedPhone
            },
            client,
            session,
            runner,
            login_token: None,
            password_token: None,
            peers: HashMap::new(),
            infos: HashMap::new(),
            copy_info: HashMap::new(),
            runtime,
        })
    }

    /// The session file (a secret: never commit it).
    #[must_use]
    pub fn session_file(&self) -> &std::path::Path {
        &self.session_file
    }

    /// The numeric api id in use.
    #[must_use]
    pub fn api_id(&self) -> i32 {
        self.credentials.api_id
    }

    /// Remember the peers of `found` (the later calls need their access hash) and return the rows.
    fn keep(&mut self, found: Vec<(PeerRef, ChatInfo)>) -> Vec<ChatInfo> {
        found
            .into_iter()
            .map(|(reference, info)| {
                self.peers.insert(info.id, reference);
                self.infos.insert(info.id, info.clone());
                info
            })
            .collect()
    }

    /// The reference of a chat the pickers showed; a chat never seen costs a full dialog listing (rare: the app
    /// passes only ids it found).
    fn peer_ref(&mut self, chat: ChatId) -> CallResult<PeerRef> {
        if !self.peers.contains_key(&chat) {
            self.chats()?;
        }
        self.peers
            .get(&chat)
            .copied()
            .ok_or_else(|| TransferError::Fatal(format!("unknown chat {chat}")))
    }

    fn require_login(&self) -> CallResult<()> {
        if self.step == LoginStep::Done {
            Ok(())
        } else {
            Err(TransferError::Fatal("not logged in".to_owned()))
        }
    }
}

impl Login for MtprotoAccount {
    fn request_code(&mut self, phone: &str) -> CallResult<LoginStep> {
        let client = self.client.clone();
        let hash = self.credentials.api_hash.clone();
        let token = self
            .runtime
            .block_on(async move { client.request_login_code(phone.trim(), &hash).await })
            .map_err(|e| map_login_error(&e))?;
        self.login_token = Some(token);
        // A new code starts the login over: a password step of an earlier try is gone.
        self.password_token = None;
        self.step = LoginStep::NeedCode;
        Ok(self.step)
    }

    fn submit_code(&mut self, code: &str) -> CallResult<LoginStep> {
        let Some(token) = self.login_token.as_ref() else {
            return Err(TransferError::Fatal("no code was requested".to_owned()));
        };
        let result = self
            .runtime
            .block_on(self.client.sign_in(token, code.trim()));
        match result {
            Ok(_) => {
                self.step = LoginStep::Done;
                self.login_token = None;
            }
            Err(SignInError::PasswordRequired(password)) => {
                self.password_token = Some(password);
                self.step = LoginStep::NeedPassword;
            }
            Err(SignInError::InvalidCode) => {
                return Err(TransferError::Fatal("PHONE_CODE_INVALID".to_owned()));
            }
            Err(SignInError::SignUpRequired) => {
                return Err(TransferError::Fatal(
                    "this phone number has no Telegram account".to_owned(),
                ));
            }
            Err(SignInError::InvalidPassword(_)) => {
                return Err(TransferError::Fatal("PASSWORD_HASH_INVALID".to_owned()));
            }
            Err(SignInError::Other(e)) => return Err(map_login_error(&e)),
        }
        Ok(self.step)
    }

    fn submit_password(&mut self, password: &str) -> CallResult<LoginStep> {
        if self.step != LoginStep::NeedPassword {
            return Err(TransferError::Fatal("no password was requested".to_owned()));
        }
        // A failed try (a wrong password, a network error, a `FLOOD_WAIT`) used the token up: a retry asks for fresh
        // SRP parameters (one `account.getPassword`) instead of failing with "no password was requested".
        let token = if let Some(token) = self.password_token.take() {
            token
        } else {
            let client = self.client.clone();
            let fresh = self
                .runtime
                .block_on(
                    async move { client.invoke(&tl::functions::account::GetPassword {}).await },
                )
                .map_err(|e| map_login_error(&e))?;
            PasswordToken::new(fresh.into())
        };
        match self
            .runtime
            .block_on(self.client.check_password(token, password))
        {
            Ok(_) => {
                self.step = LoginStep::Done;
                self.login_token = None;
                Ok(self.step)
            }
            Err(SignInError::InvalidPassword(_spent)) => {
                // The SRP parameters of a checked try are spent (`srp_id` is one-time): the next try asks again.
                Err(TransferError::Fatal("PASSWORD_HASH_INVALID".to_owned()))
            }
            Err(SignInError::Other(e)) => Err(map_login_error(&e)),
            Err(other) => Err(TransferError::Fatal(other.to_string())),
        }
    }

    fn step(&self) -> LoginStep {
        self.step
    }

    fn sign_out(&mut self) -> CallResult<()> {
        let server = if self.step == LoginStep::Done {
            self.runtime.block_on(self.client.sign_out()).map(drop)
        } else {
            Ok(())
        };
        self.client.disconnect();
        self.runner.abort();
        self.step = LoginStep::NeedPhone;
        self.login_token = None;
        self.password_token = None;
        self.peers.clear();
        self.infos.clear();
        self.copy_info.clear();
        session_store::forget(&self.session_file).map_err(|e| fatal("session file", &e))?;
        server.map_err(|e| {
            TransferError::Transient(format!(
                "the local session is deleted, but Telegram did not confirm the logout ({e}); \
                 end this device in Telegram, Settings, Devices"
            ))
        })
    }
}

impl Account for MtprotoAccount {
    fn chats(&mut self) -> CallResult<Vec<ChatInfo>> {
        self.chats_watched(&mut |_| ControlFlow::Continue(()))
    }

    fn chats_watched(
        &mut self,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<ChatInfo>> {
        self.require_login()?;
        let client = self.client.clone();
        let found = self.runtime.block_on(async move {
            let mut dialogs = client.iter_dialogs();
            let mut found = Vec::new();
            while let Some(dialog) = dialogs.next().await.map_err(|e| map_error(&e))? {
                found.extend(dialog_row(&dialog).await?);
                if watch(found.len()).is_break() {
                    return Err(TransferError::Cancelled);
                }
            }
            Ok::<_, TransferError>(found)
        })?;
        tracing::info!(chats = found.len(), "dialogs listed");
        Ok(self.keep(found))
    }

    fn recent_chats(&mut self, limit: usize) -> CallResult<Vec<ChatInfo>> {
        self.require_login()?;
        let client = self.client.clone();
        let found = self.runtime.block_on(async move {
            // One `messages.getDialogs` page for a limit up to 100.
            let mut dialogs = client.iter_dialogs().limit(limit);
            let mut found = Vec::new();
            while let Some(dialog) = dialogs.next().await.map_err(|e| map_error(&e))? {
                found.extend(dialog_row(&dialog).await?);
            }
            Ok::<_, TransferError>(found)
        })?;
        tracing::info!(chats = found.len(), "recent dialogs listed");
        Ok(self.keep(found))
    }

    fn search_chats(&mut self, query: &str, limit: usize) -> CallResult<Vec<ChatInfo>> {
        self.require_login()?;
        let client = self.client.clone();
        let request = tl::functions::contacts::Search {
            // Off: these flags are undocumented filters; the plain search covers chats, channels and people.
            broadcasts: false,
            bots: false,
            q: query.to_owned(),
            limit: i32::try_from(limit).unwrap_or(100).clamp(1, 100),
        };
        let found = self.runtime.block_on(async move {
            let tl::enums::contacts::Found::Found(answer) =
                client.invoke(&request).await.map_err(|e| map_error(&e))?;
            // `my_results`: the account's own chats and contacts; `results`: global ones (strangers, public chats
            // never joined), which may be shown but never picked.
            let mine: HashSet<PeerId> = answer.my_results.into_iter().map(PeerId::from).collect();
            let mut peers: Vec<Peer> = answer
                .chats
                .into_iter()
                .map(|chat| Peer::from_raw(&client, chat))
                .collect();
            peers.extend(
                answer
                    .users
                    .into_iter()
                    .map(|user| Peer::User(grammers_client::peer::User::from_raw(&client, user))),
            );
            let mut found = Vec::new();
            for peer in &peers {
                let reach = search_reach(&mine, peer.id());
                found.extend(row_of(peer, peer_member(peer, reach)).await?);
            }
            Ok::<_, TransferError>(found)
        })?;
        // The query is the user's own text, not a secret, but it may name a person: log only the count.
        tracing::info!(chats = found.len(), "chats searched");
        let mut found = found;
        keep_membership(found.iter_mut().map(|(_, info)| info), &self.infos);
        Ok(self.keep(found))
    }

    fn messages(&mut self, chat: ChatId) -> CallResult<Vec<Message>> {
        self.require_login()?;
        let peer = self.peer_ref(chat)?;
        let client = self.client.clone();
        let read = self.runtime.block_on(async move {
            let mut history = client.iter_messages(peer).reverse(true);
            let mut read = Vec::new();
            let mut seen = 0_usize;
            while let Some(m) = history.next().await.map_err(|e| map_error(&e))? {
                // The library fetches 100 messages a request; a long history is read at one request a second.
                seen += 1;
                if seen.is_multiple_of(HISTORY_PAGE) {
                    tokio::time::sleep(Intervals::default().history).await;
                }
                if m.action().is_some() {
                    continue;
                }
                read.push(describe(chat, &m));
            }
            Ok::<_, TransferError>(read)
        })?;
        tracing::info!(chat, messages = read.len(), "history read");
        let mut out = Vec::with_capacity(read.len());
        for (message, info) in read {
            self.copy_info.insert((chat, message.id), info);
            out.push(message);
        }
        Ok(out)
    }

    /// One request per page: Telegram narrows by kind, date and text, and [`Query::matches`] decides. Telegram's text
    /// search goes by words, so a fragment from the middle of a word may be left out.
    fn messages_page(
        &mut self,
        chat: ChatId,
        query: &Query,
        after: Option<MessageId>,
        limit: usize,
    ) -> CallResult<MessagePage> {
        self.require_login()?;
        let request = search::page_request(self.peer_ref(chat)?.into(), query, after, limit);
        let client = self.client.clone();
        let answer = self.runtime.block_on(async move {
            match request {
                search::PageRequest::Search(r) => client.invoke(&*r).await,
                search::PageRequest::History(r) => client.invoke(&r).await,
            }
            .map_err(|e| map_error(&e))
        })?;
        let read: Vec<_> = answered(answer)?
            .iter()
            .map(|m| describe_raw(chat, m))
            .collect();
        let next = search::next_after(read.iter().map(|(id, _)| *id), after);
        let mut messages = Vec::new();
        for (message, info) in read.into_iter().filter_map(|(_, described)| described) {
            if after.is_none_or(|a| message.id > a) && query.matches(&message) {
                self.copy_info.insert((chat, message.id), info);
                messages.push(message);
            }
        }
        messages.sort_by_key(|m| m.id);
        tracing::info!(chat, messages = messages.len(), "search page read");
        Ok(MessagePage { messages, next })
    }

    fn recent_messages(&mut self, chat: ChatId, limit: usize) -> CallResult<Vec<Message>> {
        self.recent_messages_watched(chat, limit, &mut |_| ControlFlow::Continue(()))
    }

    fn recent_messages_watched(
        &mut self,
        chat: ChatId,
        limit: usize,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<Message>> {
        self.require_login()?;
        let peer = self.peer_ref(chat)?;
        let client = self.client.clone();
        // Newest first, stopped by `limit` (a page is 100 messages, so 2000 is 20 requests at most); the file facts a
        // copy needs are not kept, this window is only compared with the source, never copied from.
        let mut read = self.runtime.block_on(async move {
            let mut history = client.iter_messages(peer).limit(limit);
            let mut read = Vec::new();
            while let Some(m) = history.next().await.map_err(|e| map_error(&e))? {
                if m.action().is_some() {
                    continue;
                }
                read.push(describe(chat, &m).0);
                if watch(read.len()).is_break() {
                    return Err(TransferError::Cancelled);
                }
            }
            Ok::<_, TransferError>(read)
        })?;
        read.reverse();
        tracing::info!(chat, messages = read.len(), "recent history read");
        Ok(read)
    }

    fn chat_counts(&mut self, chat: ChatId) -> CallResult<ChatCounts> {
        self.require_login()?;
        let peer = self.peer_ref(chat)?;
        let client = self.client.clone();
        // Two requests whatever the chat's size: the total (a one-message `getHistory`) and every counter at once.
        let (total, counters) = self.runtime.block_on(async move {
            let total = client
                .iter_messages(peer)
                .total()
                .await
                .map_err(|e| map_error(&e))?;
            let counters = client
                .invoke(&counters_request(peer.into()))
                .await
                .map_err(|e| map_error(&e))?;
            Ok::<_, TransferError>((total, counters))
        })?;
        let counts = counts_of(total, &counters);
        tracing::info!(chat, total = counts.total, "chat counted");
        Ok(counts)
    }

    fn peek(&mut self, chat: ChatId, limit: usize) -> CallResult<Vec<Peek>> {
        self.require_login()?;
        let peer = self.peer_ref(chat)?;
        let client = self.client.clone();
        // One page, newest first; message texts stay in memory for the window and are never logged.
        let mut read = self.runtime.block_on(async move {
            let mut history = client.iter_messages(peer).limit(limit);
            let mut read = Vec::new();
            while let Some(m) = history.next().await.map_err(|e| map_error(&e))? {
                if m.action().is_some() {
                    continue;
                }
                let (message, _) = describe(chat, &m);
                read.push(Peek {
                    sender: m.sender().and_then(Peer::name).map(str::to_owned),
                    text: overview::one_line(m.text()),
                    ..Peek::of_message(&message)
                });
            }
            Ok::<_, TransferError>(read)
        })?;
        read.reverse();
        tracing::info!(chat, messages = read.len(), "chat peeked");
        Ok(read)
    }

    fn history_page(
        &mut self,
        chat: ChatId,
        before: Option<MessageId>,
        limit: usize,
    ) -> CallResult<HistoryPage> {
        self.require_login()?;
        let peer = self.peer_ref(chat)?;
        let client = self.client.clone();
        let (read, raw, oldest) = self.runtime.block_on(async move {
            let mut history = client
                .iter_messages(peer)
                .offset_id(before.unwrap_or(0))
                .limit(limit);
            let (mut read, mut raw, mut oldest) = (Vec::new(), 0_usize, None);
            while let Some(m) = history.next().await.map_err(|e| map_error(&e))? {
                // Service messages are left out but still move the cursor.
                raw += 1;
                oldest = Some(m.id());
                if m.action().is_none() {
                    read.push(describe(chat, &m));
                }
            }
            Ok::<_, TransferError>((read, raw, oldest))
        })?;
        let mut messages = Vec::with_capacity(read.len());
        for (message, info) in read {
            self.copy_info.insert((chat, message.id), info);
            messages.push(message);
        }
        // A short page is the last one: the history ended.
        let next = if raw < limit { None } else { oldest };
        Ok(HistoryPage { messages, next })
    }

    fn resolve(&mut self, reference: &str) -> CallResult<ChatInfo> {
        self.require_login()?;
        let parsed = chat_ref::parse(reference).ok_or_else(|| {
            TransferError::Unsupported("not an id, a username or a t.me link".to_owned())
        })?;
        let seen: Vec<ChatInfo> = self.infos.values().cloned().collect();
        if let Some(found) = chat_ref::find(&seen, &parsed) {
            // A username a global search showed as a stranger is asked again: named, a person is a member.
            if found.member || !matches!(parsed, ChatRef::Username(_)) {
                return Ok(found.clone());
            }
        }
        let ChatRef::Username(name) = parsed else {
            // An id never seen: only the full dialog list can turn it into a peer (one listing, then cached).
            let chats = self.chats()?;
            return chat_ref::find(&chats, &parsed).cloned().ok_or_else(|| {
                TransferError::Unsupported("no such chat in this account".to_owned())
            });
        };
        // A username: one `contacts.resolveUsername`, without listing the dialogs.
        let client = self.client.clone();
        let (reference, info) = self.runtime.block_on(async move {
            let peer = client
                .resolve_username(&name)
                .await
                .map_err(|e| map_error(&e))?
                .ok_or_else(|| TransferError::Unsupported("no such username".to_owned()))?;
            let id = peer
                .id()
                .bot_api_dialog_id()
                .ok_or_else(|| TransferError::Unsupported("this peer is not a chat".to_owned()))?;
            let reference = peer
                .to_ref()
                .await
                .map_err(|e| TransferError::Transient(e.to_string()))?
                .ok_or_else(|| TransferError::Unsupported("this peer cannot be used".to_owned()))?;
            Ok::<_, TransferError>((
                reference,
                chat_info(id, &peer, peer_member(&peer, Reach::Named)),
            ))
        })?;
        self.peers.insert(info.id, reference);
        self.infos.insert(info.id, info.clone());
        Ok(info)
    }

    fn fresh_chat(&mut self, chat: ChatId) -> CallResult<ChatInfo> {
        self.require_login()?;
        let reference = self.peer_ref(chat)?;
        let reach = fresh_reach(self.infos.get(&chat));
        let client = self.client.clone();
        // One `users.getUsers`, `messages.getChats` or `channels.getChannels` for this peer.
        let info = self.runtime.block_on(async move {
            let peer = client
                .resolve_peer(reference)
                .await
                .map_err(|e| map_error(&e))?;
            // A group or channel says itself whether the account left it.
            let member = peer_member(&peer, reach);
            Ok::<_, TransferError>(chat_info(chat, &peer, member))
        })?;
        self.infos.insert(chat, info.clone());
        Ok(info)
    }

    fn delete_messages(&mut self, chat: ChatId, messages: &[MessageId]) -> CallResult<()> {
        self.require_login()?;
        let peer = self.peer_ref(chat)?;
        let client = self.client.clone();
        let ids = messages.to_vec();
        self.runtime.block_on(async move {
            // Telegram takes at most 100 ids per delete call.
            for batch in ids.chunks(FORWARD_BATCH) {
                client
                    .delete_messages(peer, batch)
                    .await
                    .map_err(|e| map_error(&e))?;
            }
            Ok(())
        })
    }

    fn download(&mut self, message: &Message) -> CallResult<Vec<u8>> {
        self.download_watched(message, &mut |_| ControlFlow::Continue(()))
    }

    fn download_watched(
        &mut self,
        message: &Message,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<Vec<u8>> {
        self.require_login()?;
        // `Account::download`: a message without a file gives no bytes, so text and links are still sent.
        if !message.kind.has_file() {
            return Ok(Vec::new());
        }
        let peer = self.peer_ref(message.chat)?;
        let client = self.client.clone();
        let (id, total) = (message.id, message.size);
        self.runtime.block_on(async move {
            // Fetch the message again: a file reference from an old listing may have expired.
            let fresh = client
                .get_messages_by_id(peer, &[id])
                .await
                .map_err(|e| map_error(&e))?
                .into_iter()
                .next()
                .flatten();
            let Some(media) = fresh.and_then(|m| m.media()) else {
                return Err(TransferError::Expired);
            };
            let mut chunks = client.iter_download(&media);
            let mut bytes = Vec::new();
            while let Some(chunk) = chunks.next().await.map_err(|e| map_error(&e))? {
                bytes.extend_from_slice(&chunk);
                let now = FileBytes {
                    upload: false,
                    done: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                    total,
                };
                if watch(now).is_break() {
                    return Err(TransferError::Cancelled);
                }
            }
            Ok(bytes)
        })
    }

    fn forward(
        &mut self,
        from: ChatId,
        messages: &[MessageId],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()> {
        self.require_login()?;
        let source = self.peer_ref(from)?;
        let destination = self.peer_ref(to)?;
        let client = self.client.clone();
        self.runtime.block_on(async move {
            let batches = messages
                .chunks(FORWARD_BATCH)
                .zip(sends.chunks(FORWARD_BATCH));
            for (batch, ids) in batches {
                let request = send::forward_request(source, batch, ids, destination);
                send::forwarded(client.invoke(&request).await, ids)?;
            }
            Ok(())
        })
    }

    fn send_copy(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
    ) -> CallResult<()> {
        self.send_copy_watched(message, data, send, to, &mut |_| ControlFlow::Continue(()))
    }

    fn send_copy_watched(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<()> {
        self.require_login()?;
        let destination = self.peer_ref(to)?;
        let info = self
            .copy_info
            .get(&(message.chat, message.id))
            .cloned()
            .unwrap_or_default();
        let client = self.client.clone();
        let session = Arc::clone(&self.session);
        let (kind, size) = (message.kind, data.len());
        self.runtime.block_on(async move {
            let text = text_of(&session, &info).await;
            match kind {
                ContentKind::Text | ContentKind::Link => {
                    let request = send::text_request(text, send, destination);
                    send::sent(Box::pin(client.invoke(&request)).await)
                }
                ContentKind::PollOrLocation | ContentKind::Other => {
                    Err(TransferError::Unsupported(format!(
                        "a {} cannot be re-sent as a copy",
                        kind.as_str()
                    )))
                }
                _ => {
                    let media = upload_as(&client, kind, &info, data, size, watch).await?;
                    let request = send::media_request(media, text, send, destination);
                    send::sent(Box::pin(client.invoke(&request)).await)
                }
            }
        })
    }

    /// One `messages.sendMultiMedia` call: Telegram accepts the group whole or refuses it, so a refusal leaves nothing
    /// at the destination. NOT yet tried on a real account (backlog
    /// `B-261121-tg-media-move-albums-and-improvements`): the maintainer checks it with a real album first.
    fn send_album(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()> {
        self.send_album_watched(items, sends, to, &mut |_| ControlFlow::Continue(()))
    }

    fn send_album_watched(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
        watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    ) -> CallResult<()> {
        self.require_login()?;
        let destination = self.peer_ref(to)?;
        let client = self.client.clone();
        let session = Arc::clone(&self.session);
        let prepared: Vec<(ContentKind, CopyInfo, Vec<u8>, SendId)> = items
            .iter()
            .zip(sends)
            .map(|((m, data), send)| {
                let info = self
                    .copy_info
                    .get(&(m.chat, m.id))
                    .cloned()
                    .unwrap_or_default();
                (m.kind, info, data.clone(), *send)
            })
            .collect();
        self.runtime.block_on(async move {
            let mut album = Vec::with_capacity(prepared.len());
            for (kind, info, data, send) in prepared {
                if !matches!(
                    kind,
                    ContentKind::Photo
                        | ContentKind::Video
                        | ContentKind::Document
                        | ContentKind::Audio
                ) {
                    return Err(TransferError::Unsupported(format!(
                        "a {} cannot be part of an album",
                        kind.as_str()
                    )));
                }
                let size = data.len();
                let media = upload_as(&client, kind, &info, data, size, watch).await?;
                // An album holds only media Telegram already stores: this turns the uploaded parts into one.
                let stored = client
                    .upload_media(destination, media)
                    .await
                    .map_err(|e| map_error(&e))?
                    .and_then(|m| m.to_raw_input_media())
                    .ok_or_else(|| {
                        TransferError::Transient("Telegram did not store an album item".to_owned())
                    })?;
                let text = text_of(&session, &info).await;
                album.push(send::album_item(stored, text, send));
            }
            let request = send::album_request(album, destination);
            send::sent(Box::pin(client.invoke(&request)).await)
        })
    }
}

/// The text and formatting of a copy. A mention by name needs the person's access hash, which the session keeps for
/// everyone seen so far; for an unknown person it is 0, as the library's own sends do.
async fn text_of(session: &SqliteSession, info: &CopyInfo) -> send::Text {
    let mut entities = info.entities.clone().unwrap_or_default();
    for entity in &mut entities {
        if let tl::enums::MessageEntity::MentionName(mention) = entity {
            let known = match PeerId::user(mention.user_id) {
                Some(id) => session.peer_ref(id).await.ok().flatten(),
                None => None,
            };
            let user = known.map_or_else(
                || {
                    tl::types::InputUser {
                        user_id: mention.user_id,
                        access_hash: 0,
                    }
                    .into()
                },
                tl::enums::InputUser::from,
            );
            *entity = tl::types::InputMessageEntityMentionName {
                offset: mention.offset,
                length: mention.length,
                user_id: user,
            }
            .into();
        }
    }
    send::Text {
        text: info.text.clone(),
        entities: (!entities.is_empty()).then_some(entities),
    }
}

/// Upload one file and describe it as the kind of media the original was.
#[expect(
    clippy::future_not_send,
    reason = "driven by `block_on` on the calling thread; the watcher is not shared"
)]
async fn upload_as(
    client: &Client,
    kind: ContentKind,
    info: &CopyInfo,
    data: Vec<u8>,
    size: usize,
    watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
) -> CallResult<tl::enums::InputMedia> {
    let name = info.name.clone().unwrap_or_else(|| default_name(kind));
    let uploaded = upload(client, data, size, name.clone(), watch).await?;
    Ok(if kind == ContentKind::Photo {
        send::photo(uploaded)
    } else {
        send::document(uploaded, name, info.mime.clone(), attributes_of(info))
    })
}

/// Upload one file without sending it. A `watch` that breaks, on the way or after the last byte, ends it with
/// [`TransferError::Cancelled`]: parts no message refers to are dropped by Telegram.
#[expect(
    clippy::future_not_send,
    reason = "driven by `block_on` on the calling thread; the watcher is not shared"
)]
async fn upload(
    client: &Client,
    data: Vec<u8>,
    size: usize,
    name: String,
    watch: &mut dyn FnMut(FileBytes) -> ControlFlow<()>,
) -> CallResult<Uploaded> {
    let mut stream = Counted::new(data, watch);
    let uploaded = client.upload_stream(&mut stream, size, name).await;
    if stream.cancelled {
        return Err(TransferError::Cancelled);
    }
    let uploaded = uploaded.map_err(|e| map_error(&InvocationError::Io(e)))?;
    let total = u64::try_from(size).unwrap_or(u64::MAX);
    let all = FileBytes {
        upload: true,
        done: total,
        total,
    };
    if (stream.watch)(all).is_break() {
        return Err(TransferError::Cancelled);
    }
    Ok(uploaded)
}

/// A file being uploaded, telling how much of it the upload has taken.
struct Counted<'w> {
    data: Cursor<Vec<u8>>,
    watch: &'w mut dyn FnMut(FileBytes) -> ControlFlow<()>,
    /// `watch` broke: the reading fails from here on.
    cancelled: bool,
}

impl<'w> Counted<'w> {
    fn new(data: Vec<u8>, watch: &'w mut dyn FnMut(FileBytes) -> ControlFlow<()>) -> Self {
        Self {
            data: Cursor::new(data),
            watch,
            cancelled: false,
        }
    }
}

impl tokio::io::AsyncRead for Counted<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.cancelled {
            return Poll::Ready(Err(std::io::Error::other("stopped on request")));
        }
        let before = buf.filled().len();
        let read = Pin::new(&mut self.data).poll_read(cx, buf);
        if buf.filled().len() > before {
            let done = self.data.position();
            let total = u64::try_from(self.data.get_ref().len()).unwrap_or(u64::MAX);
            let now = FileBytes {
                upload: true,
                done,
                total,
            };
            if (self.watch)(now).is_break() {
                self.cancelled = true;
                return Poll::Ready(Err(std::io::Error::other("stopped on request")));
            }
        }
        read
    }
}

/// A file name for an upload whose message had none.
fn default_name(kind: crate::model::ContentKind) -> String {
    use crate::model::ContentKind as K;
    match kind {
        K::Photo => "photo.jpg",
        K::Video => "video.mp4",
        K::VoiceNote => "voice.ogg",
        K::Audio => "audio.mp3",
        K::StickerGif => "sticker.webp",
        _ => "file",
    }
    .to_owned()
}

/// The video and audio attributes a re-sent document repeats.
fn attributes_of(info: &CopyInfo) -> Vec<Attribute> {
    let mut all = Vec::new();
    if let Some((duration, w, h)) = info.video {
        all.push(Attribute::Video {
            round_message: info.facts.round,
            supports_streaming: true,
            duration: Duration::from_secs_f64(duration.max(0.0)),
            w,
            h,
        });
    }
    if let Some((seconds, title, performer)) = &info.audio {
        let duration = Duration::from_secs(u64::try_from(*seconds).unwrap_or(0));
        all.push(if info.facts.voice {
            Attribute::Voice {
                duration,
                waveform: None,
            }
        } else {
            Attribute::Audio {
                duration,
                title: title.clone(),
                performer: performer.clone(),
            }
        });
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_errors_reach_the_core_vocabulary() {
        let rpc = |code, name: &str, value| {
            InvocationError::Rpc(grammers_client::sender::RpcError {
                code,
                name: name.to_owned(),
                value,
                caused_by: None,
            })
        };
        assert_eq!(
            map_error(&rpc(420, "FLOOD_WAIT", Some(12))),
            TransferError::FloodWait { seconds: 12 }
        );
        assert_eq!(
            map_error(&rpc(400, "CHAT_FORWARDS_RESTRICTED", None)),
            TransferError::ForwardRestricted
        );
        assert_eq!(
            map_login_error(&rpc(400, "PHONE_CODE_INVALID", None)),
            TransferError::Fatal("PHONE_CODE_INVALID".to_owned())
        );
    }

    #[test]
    fn a_search_finds_the_text_of_a_message_without_media() {
        let (message, _) = describe_parts(
            2,
            Parts {
                id: 5,
                text: "Holiday in Lviv",
                entities: None,
                media: None,
                grouped_id: None,
                date: 60,
            },
        );
        let query = crate::chunk::Query {
            text: Some("holiday".to_owned()),
            ..crate::chunk::Query::of_kinds(crate::model::ContentFilter::only([
                crate::model::ContentKind::Text,
            ]))
        };
        assert!(query.matches(&message));
    }

    #[test]
    fn io_hiccups_are_retried_and_a_bad_dc_is_fatal() {
        let io = InvocationError::Io(std::io::Error::other("reset"));
        assert!(matches!(map_error(&io), TransferError::Transient(_)));
        assert!(matches!(
            map_error(&InvocationError::InvalidDc),
            TransferError::Fatal(_)
        ));
    }

    #[test]
    fn the_counts_are_one_counters_request_over_every_kind_but_text() {
        use tl::enums::MessagesFilter as F;
        let request = counters_request(tl::enums::InputPeer::PeerSelf);
        assert_eq!(request.peer, tl::enums::InputPeer::PeerSelf);
        assert_eq!(request.saved_peer_id, None);
        assert_eq!(request.top_msg_id, None);
        assert_eq!(
            request.filters,
            vec![
                F::InputMessagesFilterPhotos,
                F::InputMessagesFilterVideo,
                F::InputMessagesFilterDocument,
                F::InputMessagesFilterRoundVoice,
                F::InputMessagesFilterMusic,
                F::InputMessagesFilterGif,
                F::InputMessagesFilterUrl,
                F::InputMessagesFilterPoll,
                F::InputMessagesFilterGeo,
            ]
        );
    }

    #[test]
    fn the_counters_answer_maps_to_kinds_and_text_takes_the_rest() {
        use tl::enums::MessagesFilter as F;
        let counter = |filter, count| {
            tl::enums::messages::SearchCounter::Counter(tl::types::messages::SearchCounter {
                inexact: false,
                filter,
                count,
            })
        };
        let answer = [
            counter(F::InputMessagesFilterGeo, 2),
            counter(F::InputMessagesFilterPhotos, 40),
            counter(F::InputMessagesFilterPoll, 1),
            counter(F::InputMessagesFilterRoundVoice, 7),
        ];
        let counts = counts_of(100, &answer);
        assert_eq!(counts.total, 100);
        assert_eq!(counts.get(ContentKind::Photo), 40);
        assert_eq!(counts.get(ContentKind::VoiceNote), 7);
        assert_eq!(counts.get(ContentKind::PollOrLocation), 3);
        assert_eq!(counts.get(ContentKind::Video), 0);
        assert_eq!(counts.get(ContentKind::Text), 50);
        assert!(!counts.exact);
    }

    #[test]
    fn a_document_reads_its_attributes() {
        let doc = tl::types::Document {
            id: 7,
            access_hash: 0,
            file_reference: Vec::new(),
            date: 0,
            mime_type: "video/mp4".to_owned(),
            size: 10,
            thumbs: None,
            video_thumbs: None,
            dc_id: 1,
            attributes: vec![
                tl::enums::DocumentAttribute::Video(tl::types::DocumentAttributeVideo {
                    round_message: true,
                    supports_streaming: false,
                    nosound: false,
                    duration: 3.0,
                    w: 240,
                    h: 240,
                    preload_prefix_size: None,
                    video_start_ts: None,
                    video_codec: None,
                }),
                tl::enums::DocumentAttribute::Filename(tl::types::DocumentAttributeFilename {
                    file_name: "note.mp4".to_owned(),
                }),
            ],
        };
        let info = document_info(&doc);
        assert!(info.facts.video && info.facts.round && !info.facts.audio);
        assert_eq!(info.name.as_deref(), Some("note.mp4"));
        assert_eq!(
            telegram_map::document_kind(info.facts),
            crate::model::ContentKind::VoiceNote
        );
    }

    /// A client that never connects: its sender pool runner is dropped unstarted, so no request leaves.
    fn offline_client() -> Client {
        let session = grammers_client::session::storages::MemorySession::default();
        let SenderPool { handle, .. } = SenderPool::new(Arc::new(session), 0);
        Client::new(handle)
    }

    /// A user with no flags set, as `users.getUsers` could send it.
    fn raw_user(id: i64) -> tl::types::User {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&id.to_le_bytes());
        <tl::types::User as tl::Deserializable>::from_bytes(&bytes).expect("a bare user")
    }

    fn user_peer(client: &Client, user: tl::enums::User) -> Peer {
        Peer::User(grammers_client::peer::User::from_raw(client, user))
    }

    fn basic_group(left: bool, deactivated: bool) -> tl::enums::Chat {
        tl::enums::Chat::Chat(tl::types::Chat {
            creator: false,
            left,
            deactivated,
            call_active: false,
            call_not_empty: false,
            noforwards: false,
            id: 10,
            title: "Group".to_owned(),
            photo: tl::enums::ChatPhoto::Empty,
            participants_count: 3,
            date: 1_700_000_000,
            version: 1,
            migrated_to: None,
            admin_rights: None,
            default_banned_rights: None,
        })
    }

    fn channel_forbidden(broadcast: bool) -> tl::enums::Chat {
        tl::enums::Chat::ChannelForbidden(tl::types::ChannelForbidden {
            broadcast,
            megagroup: !broadcast,
            monoforum: false,
            id: 20,
            access_hash: 1,
            title: "Banned".to_owned(),
            until_date: None,
        })
    }

    fn community_forbidden() -> tl::enums::Chat {
        tl::enums::Chat::CommunityForbidden(tl::types::CommunityForbidden {
            id: 30,
            access_hash: Some(1),
            title: "Gone".to_owned(),
        })
    }

    const ALL: [Reach; 3] = [Reach::Mine, Reach::Named, Reach::Global];

    #[test]
    fn a_forbidden_channel_or_community_is_no_member_however_found() {
        let client = offline_client();
        // grammers turns these into a plain channel and community with `left: false`.
        let channel = Peer::from_raw(&client, channel_forbidden(true));
        let community = Peer::from_raw(&client, community_forbidden());
        let megagroup = Peer::from_raw(&client, channel_forbidden(false));
        assert!(matches!(channel, Peer::Channel(_)));
        assert!(matches!(community, Peer::Community(_)));
        assert!(matches!(megagroup, Peer::Group(_)));
        for reach in ALL {
            assert!(!peer_member(&channel, reach));
            assert!(!peer_member(&community, reach));
            assert!(!peer_member(&megagroup, reach));
        }
    }

    #[test]
    fn a_channel_says_itself_whether_the_account_is_in_it() {
        let client = offline_client();
        let mut peer = Peer::from_raw(&client, channel_forbidden(true));
        let Peer::Channel(c) = &mut peer else {
            panic!("a broadcast channel");
        };
        // A joined channel carries its join date.
        c.raw.date = 1_700_000_000;
        for reach in ALL {
            assert!(peer_member(&peer, reach));
        }
        if let Peer::Channel(c) = &mut peer {
            c.raw.left = true;
        }
        for reach in ALL {
            assert!(!peer_member(&peer, reach));
        }
        let mut community = Peer::from_raw(&client, community_forbidden());
        if let Peer::Community(c) = &mut community {
            c.raw.date = 1_700_000_000;
        }
        assert!(peer_member(&community, Reach::Global));
    }

    #[test]
    fn a_basic_group_left_deactivated_or_gone_is_no_member() {
        let client = offline_client();
        let gone = [
            basic_group(true, false),
            basic_group(false, true),
            tl::enums::Chat::Forbidden(tl::types::ChatForbidden {
                id: 11,
                title: "Removed".to_owned(),
            }),
            tl::enums::Chat::Empty(tl::types::ChatEmpty { id: 12 }),
        ];
        for reach in ALL {
            assert!(peer_member(
                &Peer::from_raw(&client, basic_group(false, false)),
                reach
            ));
            for raw in &gone {
                assert!(!peer_member(&Peer::from_raw(&client, raw.clone()), reach));
            }
        }
    }

    #[test]
    fn a_person_is_a_member_unless_a_global_stranger_and_a_deleted_one_only_a_source() {
        let client = offline_client();
        let stranger = user_peer(&client, tl::enums::User::User(raw_user(5)));
        assert!(peer_member(&stranger, Reach::Mine));
        assert!(peer_member(&stranger, Reach::Named));
        assert!(!peer_member(&stranger, Reach::Global));
        let mut contact = raw_user(6);
        contact.contact = true;
        let mut me = raw_user(7);
        me.is_self = true;
        for known in [contact, me] {
            assert!(peer_member(
                &user_peer(&client, tl::enums::User::User(known)),
                Reach::Global
            ));
        }
        let mut deleted = raw_user(8);
        deleted.deleted = true;
        deleted.contact = true;
        let deleted = user_peer(&client, tl::enums::User::User(deleted));
        let empty = user_peer(
            &client,
            tl::enums::User::Empty(tl::types::UserEmpty { id: 9 }),
        );
        // A deleted account in the dialogs: still a source (its history is there), marked so it is no destination.
        // A contact no more: found only globally, it is a stranger.
        assert!(peer_member(&deleted, Reach::Mine));
        assert!(!peer_member(&deleted, Reach::Global));
        let row = chat_info(8, &deleted, peer_member(&deleted, Reach::Mine));
        assert!(row.usable_as(crate::model::Role::Source));
        assert!(!row.usable_as(crate::model::Role::Destination));
        // No name of its own: titled as Telegram shows it, so the list and the word "deleted" find it.
        assert_eq!(row.title, DELETED_TITLE);
        assert_eq!(
            crate::chat_ref::search(std::slice::from_ref(&row), "deleted").len(),
            1
        );
        assert!(!chat_info(5, &stranger, true).deleted);
        for reach in ALL {
            assert!(!peer_member(&empty, reach));
        }
    }

    fn row(id: ChatId, member: bool) -> ChatInfo {
        ChatInfo {
            id,
            title: String::new(),
            username: None,
            kind: ChatKind::Private,
            protected: false,
            content: ContentStats::default(),
            member,
            deleted: false,
            pinned: false,
        }
    }

    #[test]
    fn a_pin_counts_in_the_main_list_only() {
        let dialog = |pinned, folder_id| {
            tl::enums::Dialog::Dialog(tl::types::Dialog {
                pinned,
                unread_mark: false,
                view_forum_as_messages: false,
                peer: tl::enums::Peer::User(tl::types::PeerUser { user_id: 1 }),
                top_message: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                unread_count: 0,
                unread_mentions_count: 0,
                unread_reactions_count: 0,
                unread_poll_votes_count: 0,
                notify_settings: tl::enums::PeerNotifySettings::Settings(
                    tl::types::PeerNotifySettings {
                        show_previews: None,
                        silent: None,
                        mute_until: None,
                        ios_sound: None,
                        android_sound: None,
                        other_sound: None,
                        stories_muted: None,
                        stories_hide_sender: None,
                        stories_ios_sound: None,
                        stories_android_sound: None,
                        stories_other_sound: None,
                    },
                ),
                pts: None,
                draft: None,
                folder_id,
                ttl_period: None,
            })
        };
        assert!(main_list_pinned(&dialog(true, None)));
        assert!(main_list_pinned(&dialog(true, Some(0))));
        assert!(!main_list_pinned(&dialog(true, Some(ARCHIVE_FOLDER))));
        assert!(!main_list_pinned(&dialog(false, None)));
    }

    #[test]
    fn a_search_names_the_account_s_own_results_mine_and_keeps_a_membership_seen() {
        let mine: HashSet<PeerId> = std::iter::once(PeerId::user_unchecked(1)).collect();
        assert_eq!(search_reach(&mine, PeerId::user_unchecked(1)), Reach::Mine);
        assert_eq!(
            search_reach(&mine, PeerId::user_unchecked(2)),
            Reach::Global
        );
        let known: HashMap<ChatId, ChatInfo> = [(1, row(1, true)), (2, row(2, false))]
            .into_iter()
            .collect();
        let mut found = [row(1, false), row(2, false), row(3, false), row(4, true)];
        keep_membership(found.iter_mut(), &known);
        let members: Vec<bool> = found.iter().map(|c| c.member).collect();
        assert_eq!(members, [true, false, false, true]);
    }

    #[test]
    fn a_start_check_treats_only_a_seen_stranger_as_found_globally() {
        assert_eq!(fresh_reach(None), Reach::Named);
        assert_eq!(fresh_reach(Some(&row(1, true))), Reach::Named);
        assert_eq!(fresh_reach(Some(&row(1, false))), Reach::Global);
    }
}
