//! The data types of the API. Every type derives `TS`: `bindings.rs` writes them to `app/ui/src/api/generated/*.ts`,
//! the only types the Vue code may use for backend data. Secrets (phone codes, passwords, api hash) travel inward only.

use serde::{Deserialize, Serialize};
use tgferry_core::model::ContentKind;
use ts_rs::TS;

/// UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    /// Ukrainian (the default); the text files are `ua.txt` and `GUIDE.md`.
    Ua,
    /// English.
    En,
}

/// Why a call failed; the UI maps each code to a translated message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The arguments are not valid.
    Invalid,
    /// An unknown command name.
    UnknownCommand,
    /// The api id and hash are not saved yet.
    NoCredentials,
    /// The account must log in first.
    NotLoggedIn,
    /// A chat id is not one of the account's chats.
    UnknownChat,
    /// Source and destination are the same chat.
    SameChat,
    /// Secret chats cannot be moved.
    SecretChat,
    /// The chat was found by the global search, but the account is not in it: it is neither a source nor a
    /// destination.
    NotMember,
    /// No content type is ticked.
    NoKinds,
    /// A transfer is running or another Telegram call is in progress; try again in a moment.
    Busy,
    /// A date is not `YYYY-MM-DD`, or the start is after the end.
    BadDateRange,
    /// The report file name is not a plain name ending in `.json` or `.csv`.
    BadReportName,
    /// No transfer has ended in this run, so there is no report to save.
    NoReport,
    /// Deleting needs a finished transfer of this run.
    NotFinished,
    /// The count the user confirmed is not the number of messages that would be deleted now.
    ConfirmMismatch,
    /// The user stopped the step before it changed anything.
    Stopped,
    /// The user stopped a read (listing every chat, the destination's newest messages).
    ReadStopped,
    /// The real Telegram client is not built in yet (only the demo works).
    NotImplemented,
    /// Telegram refused the call (wrong code or password, banned, flood wait); `message` has the detail.
    Telegram,
    /// Telegram asks to wait before the next request (`FLOOD_WAIT`); `message` has the seconds.
    FloodWait,
    /// A file could not be read or written.
    Files,
    /// A bug or a poisoned state.
    Internal,
}

/// The error of every API call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct ApiError {
    /// Stable code for the UI.
    pub code: ErrorCode,
    /// English detail, shown as "details". Never contains a secret.
    pub message: String,
    /// The seconds Telegram asked to wait, for a resume to count them down; never sent to the UI.
    #[serde(skip)]
    #[ts(skip)]
    pub wait_seconds: Option<u32>,
}

impl ApiError {
    /// A new error.
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            wait_seconds: None,
        }
    }
}

/// Where a login stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LoginState {
    /// No session.
    LoggedOut,
    /// A code was sent.
    CodeSent,
    /// The account has 2FA: the password is needed.
    PasswordNeeded,
    /// Logged in.
    LoggedIn,
}

/// Login state of the one account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct AccountStatus {
    /// Where its login stands.
    pub state: LoginState,
}

/// What is known about the saved api keys (the hash is never sent out).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CredentialsInfo {
    /// Both values are saved.
    pub configured: bool,
    /// The saved api id.
    pub api_id: Option<i32>,
}

/// Save the api keys from my.telegram.org.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CredentialsSave {
    /// Numeric app id.
    pub api_id: i32,
    /// App hash (a secret).
    pub api_hash: String,
}

/// Start a login: send the code to this phone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LoginPhone {
    /// Phone number, international format.
    pub phone: String,
}

/// Send the login code (or the 2FA password in `secret` of [`LoginSecret`]).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LoginSecret {
    /// The code or the password.
    pub secret: String,
}

macro_rules! redacted_debug {
    ($($t:ident),+) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($t), " { .. }"))
            }
        }
    )+};
}

// These carry secrets (api hash, phone, code, password): `{:?}` must never print them.
redacted_debug!(CredentialsSave, LoginPhone, LoginSecret);

/// A content type the user can tick (mirrors `tgferry_core::model::ContentKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ContentType {
    /// Text messages.
    Text,
    /// Photos.
    Photo,
    /// Videos.
    Video,
    /// Files.
    Document,
    /// Voice messages and video notes.
    VoiceNote,
    /// Music and audio files.
    Audio,
    /// Stickers and GIFs.
    StickerGif,
    /// Messages with a link.
    Link,
    /// Polls and locations.
    PollOrLocation,
    /// Anything else.
    Other,
}

impl From<ContentKind> for ContentType {
    fn from(k: ContentKind) -> Self {
        match k {
            ContentKind::Text => Self::Text,
            ContentKind::Photo => Self::Photo,
            ContentKind::Video => Self::Video,
            ContentKind::Document => Self::Document,
            ContentKind::VoiceNote => Self::VoiceNote,
            ContentKind::Audio => Self::Audio,
            ContentKind::StickerGif => Self::StickerGif,
            ContentKind::Link => Self::Link,
            ContentKind::PollOrLocation => Self::PollOrLocation,
            ContentKind::Other => Self::Other,
        }
    }
}

impl From<ContentType> for ContentKind {
    fn from(k: ContentType) -> Self {
        match k {
            ContentType::Text => Self::Text,
            ContentType::Photo => Self::Photo,
            ContentType::Video => Self::Video,
            ContentType::Document => Self::Document,
            ContentType::VoiceNote => Self::VoiceNote,
            ContentType::Audio => Self::Audio,
            ContentType::StickerGif => Self::StickerGif,
            ContentType::Link => Self::Link,
            ContentType::PollOrLocation => Self::PollOrLocation,
            ContentType::Other => Self::Other,
        }
    }
}

/// Messages and bytes of one content type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct KindRow {
    /// The content type.
    pub kind: ContentType,
    /// Messages of the type.
    pub count: u32,
    /// Their size in bytes.
    pub bytes: u64,
}

/// One chat with its counts per content type.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts the picker shows side by side (protected, counted, member, deleted); a wire row, not a state machine"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatRow {
    /// Chat id.
    pub id: i64,
    /// Title.
    pub title: String,
    /// `private`, `group`, `channel` or `secret`.
    pub kind: String,
    /// Saving is restricted: forwarding is refused, the fallback is download and send as a copy.
    pub protected: bool,
    /// Every content type with its count and size (zero rows included, in a fixed order).
    pub kinds: Vec<KindRow>,
    /// All messages together.
    pub total: u32,
    /// Public username without the `@`, when the chat has one.
    pub username: Option<String>,
    /// The counts are real. The real client reads a history only when a chat is previewed, so a listing carries none.
    pub counted: bool,
    /// The account is in this chat. A global search result (a stranger, a public channel never joined) is not: it is
    /// shown marked and cannot be picked.
    pub member: bool,
    /// A person whose account is deleted: a source (its history is still there), never a destination.
    pub deleted: bool,
    /// Pinned in Telegram itself (not the app's star).
    pub pinned: bool,
}

/// What a chat picker's search box holds: part of a title, an `@username`, a `t.me` link or an id; empty for the
/// recent chats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatQuery {
    /// The text.
    pub query: String,
    /// Search every dialog of the account, not only the recent ones: lists them all first (slower, kept for a while;
    /// later queries use the list too). Finds an old chat the server search cannot, such as a deleted account.
    #[serde(default)]
    #[ts(optional)]
    pub all: Option<bool>,
    /// The chats starred in the app: the recent list (an empty query) also holds those it does not show.
    #[serde(default)]
    #[ts(optional)]
    pub starred: Option<Vec<i64>>,
}

/// How a picker answer was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum FoundBy {
    /// The query was empty: the recent chats (pinned first).
    Recent,
    /// Too short for Telegram's search: the recent chats that match.
    TooShort,
    /// An id, a username or a link.
    Reference,
    /// The recent chats that match plus Telegram's search.
    Search,
}

/// One answer of a chat picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatSearchResult {
    /// The chats, the closest first (a bounded page).
    pub chats: Vec<ChatRow>,
    /// How they were found.
    pub found_by: FoundBy,
    /// The shortest query Telegram's search is asked for.
    pub min_query: u32,
    /// Every dialog of the account is listed and searched (after a query with `all`), not only the recent ones.
    pub every_dialog: bool,
    /// A starred chat is older than the recent list and every chat was never listed for it: a query with `all`
    /// brings it.
    pub starred_missing: bool,
}

/// Settings the user may change in the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SettingsInfo {
    /// Keep the session after the app closes (the next start is logged in).
    pub stay_logged_in: bool,
}

/// What deleting the moved messages of the last finished transfer would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DeleteInfo {
    /// Title of the source chat.
    pub title: String,
    /// Messages verified as moved that are still in the source chat.
    pub count: u32,
}

/// How far a delete check or a deletion is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DeleteStatus {
    /// While the source chat is read: messages read so far.
    pub reading: Option<u32>,
    /// Messages to delete (0 until the deletion starts).
    pub total: u32,
    /// Messages deleted so far.
    pub deleted: u32,
    /// While the check sits out a flood wait of Telegram: when it ends (Unix ms).
    #[ts(type = "number | null")]
    pub resume_at_ms: Option<i64>,
}

/// Confirm the deletion: the count that was shown must still be the count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DeleteRequest {
    /// The number the user confirmed.
    pub confirm_count: u32,
}

/// What the deletion did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DeleteResult {
    /// Messages asked to delete.
    pub requested: u32,
    /// Messages Telegram confirmed deleted.
    pub deleted: u32,
    /// Messages still in the chat (never retried by the app).
    pub failed: u32,
    /// English detail of the refusal, when there was one.
    pub message: Option<String>,
}

/// How messages travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TransferMode {
    /// A server-side forward: fast, the source label stays.
    Forward,
    /// Download and send again as a copy, without the label.
    Copy,
}

/// Ask what a transfer from one chat would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PreviewRequest {
    /// Source chat id.
    pub from: i64,
    /// The destination chat id, once it is picked: the preview then also counts the files already there (it reads the
    /// newest part of that chat's history). Absent: nothing is counted as already there.
    #[serde(default)]
    #[ts(optional)]
    pub to: Option<i64>,
    /// The ticked content types.
    pub kinds: Vec<ContentType>,
    /// Copy without the source label even where forwarding works.
    pub copy_without_label: bool,
    /// The optional range and limits of the transfer.
    #[serde(default, flatten)]
    #[ts(flatten)]
    pub range: RangeRequest,
}

/// Start counting the whole history of one source chat in the background ("Count all").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CountRequest {
    /// The source chat id.
    pub chat: i64,
}

/// Where the count of a whole history stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CountState {
    /// No count was asked.
    Idle,
    /// Reading the history page by page.
    Running,
    /// The whole history is read: a preview of this chat now counts all of it.
    Complete,
    /// Stopped on request; what was read so far is kept (a preview counts at least that).
    Cancelled,
    /// Stopped by an error; `message` has the detail.
    Failed,
}

/// The count of a whole history: how far it got.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CountStatus {
    /// The chat being (or last) counted.
    pub chat: Option<i64>,
    /// State.
    pub state: CountState,
    /// Messages read so far.
    pub read: u32,
    /// About how many messages the chat holds (Telegram's counter), when known.
    pub expected: Option<u32>,
    /// Why it failed.
    pub message: Option<String>,
    /// While a running count waits for Telegram: when the wait ends (Unix ms).
    #[ts(type = "number | null")]
    pub resume_at_ms: Option<i64>,
}

/// How a read outside a transfer (a search, a preview, the list) is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PreviewWait {
    /// When the flood wait ends (Unix ms); none when no preview waits.
    #[ts(type = "number | null")]
    pub resume_at_ms: Option<i64>,
    /// While every chat of the account is listed: chats listed so far.
    pub listed: Option<u32>,
    /// While the destination's newest messages are read: messages read so far.
    pub destination: Option<u32>,
}

/// Ask for the quick look at one chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatOverviewRequest {
    /// The chat id.
    pub chat: i64,
}

/// Messages of one content type (no size: counted without reading the history).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct KindCount {
    /// The content type.
    pub kind: ContentType,
    /// Messages of the type.
    pub count: u32,
}

/// One of the newest messages of a chat, as the overview shows it (nothing downloaded).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RecentMessage {
    /// Message id.
    pub id: i32,
    /// When it was sent (Unix seconds); 0 when unknown.
    pub date: i64,
    /// What it is.
    pub kind: ContentType,
    /// Who sent it, when known.
    pub sender: Option<String>,
    /// The text or caption, one line, cut.
    pub text: Option<String>,
    /// The file name of a document.
    pub file_name: Option<String>,
    /// The file size in bytes (0 without a file).
    pub size: u64,
}

/// The quick look at one chat: what it holds and its newest messages, so the user sees it is the right chat. Read
/// without walking the history (a few requests whatever the chat's size).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatOverview {
    /// The chat id.
    pub chat: i64,
    /// Title.
    pub title: String,
    /// All messages of the chat.
    pub total: u32,
    /// Messages per content type, only the types the chat has, in the fixed order of the UI.
    pub kinds: Vec<KindCount>,
    /// The counts are exact. False: from Telegram's counters, which are close but not exact per type.
    pub exact: bool,
    /// The newest messages (at most 5), oldest first.
    pub recent: Vec<RecentMessage>,
}

/// The optional limits of a transfer; the same fields in the preview and start requests. An empty or absent date is
/// open on that side.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RangeRequest {
    /// First day to move, `YYYY-MM-DD` (UTC).
    #[serde(default)]
    #[ts(optional)]
    pub since: Option<String>,
    /// Last day to move, `YYYY-MM-DD` (UTC), to the end of that day.
    #[serde(default)]
    #[ts(optional)]
    pub until: Option<String>,
    /// Stop before the unit that would take the plan over this many messages.
    #[serde(default)]
    #[ts(optional)]
    pub max_messages: Option<u32>,
    /// Stop before the unit that would take the plan over this many bytes.
    #[serde(default)]
    #[ts(optional)]
    pub max_bytes: Option<u64>,
}

/// The preview of a transfer (a dry run: nothing is downloaded or sent).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PreviewInfo {
    /// Title of the source chat.
    pub title: String,
    /// Which mode applies to this chat.
    pub mode: TransferMode,
    /// The chat forbids forwarding, so the mode is a copy whatever the toggle says.
    pub restricted: bool,
    /// Count and size per content type of the whole chat.
    pub kinds: Vec<KindRow>,
    /// Messages the ticked types would move.
    pub selected: u32,
    /// Their size in bytes.
    pub selected_bytes: u64,
    /// Left out: the file expired on the server.
    pub expired: u32,
    /// Left out: already moved.
    pub duplicates: u32,
    /// Of `selected`, the albums that travel as one unit each (shown as "album, N items").
    pub albums: u32,
    /// Messages inside those albums.
    pub album_items: u32,
    /// Left out: units after the cut of a count or size limit.
    pub skipped_by_limit: u32,
    /// Left out: the destination chat already holds the file (0 until the request names the destination).
    pub at_destination: u32,
    /// The whole source history was read. False: the read stopped at its time limit, so every count and size above
    /// is a lower bound ("at least"), from the newest part of the chat; `count_start` counts all of it.
    pub complete: bool,
}

/// The plan as text: one line per unit (first message id, kind, size, album members, whether a caption exists).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PlanList {
    /// Units in the plan.
    pub units: u32,
    /// The first lines (at most 1000).
    pub lines: Vec<String>,
    /// Units not in `lines`.
    pub more: u32,
    /// The whole source history was read. False: the plan covers its newest part only (as the preview's `complete`).
    pub complete: bool,
}

/// Which saved position to look up: the chats and the selection a run would use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PositionRequest {
    /// Source chat id.
    pub from: i64,
    /// Destination chat id.
    pub to: i64,
    /// The ticked content types.
    pub kinds: Vec<ContentType>,
    /// The dates (the limits do not count: a page-by-page run takes none).
    #[serde(default, flatten)]
    #[ts(flatten)]
    pub range: RangeRequest,
    /// The search text.
    #[serde(default)]
    #[ts(optional)]
    pub search: Option<String>,
}

/// Whether a position is saved for the chosen chats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum PositionKind {
    /// No position is saved.
    None,
    /// Saved for these types, dates and search: a page-by-page run goes on after it.
    ThisChoice,
    /// Saved for other types, dates or search: this choice starts from the oldest message.
    OtherChoice,
}

/// What is saved for one source and destination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SavedPosition {
    /// Whether a position exists.
    pub kind: PositionKind,
    /// The last handled message id (`this_choice` only).
    pub after: Option<i32>,
    /// Messages of the source already moved to the destination.
    pub moved: u32,
    /// When the progress was last saved (Unix ms); none when nothing is saved.
    #[ts(type = "number | null")]
    pub saved_at_ms: Option<i64>,
}

/// Save the report of the last ended transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReportSaveRequest {
    /// A plain file name ending in `.json` or `.csv`; the file goes to the `reports` folder in the app's data folder.
    pub file_name: String,
}

/// Where the report was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReportSaved {
    /// The full path of the file.
    pub path: String,
}

/// Start (or resume) a transfer: one source chat to one destination chat of the same account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TransferRequest {
    /// Source chat id.
    pub from: i64,
    /// Destination chat id.
    pub to: i64,
    /// The ticked content types (at least one).
    pub kinds: Vec<ContentType>,
    /// Copy without the source label even where forwarding works.
    pub copy_without_label: bool,
    /// The optional range and limits of the transfer.
    #[serde(default, flatten)]
    #[ts(flatten)]
    pub range: RangeRequest,
    /// Big chats: read the source this many matches at a time (at least 20) and keep a resume cursor. Not with
    /// `max_messages` or `max_bytes`; `search` alone turns it on with the default page.
    #[serde(default)]
    #[ts(optional)]
    pub page_size: Option<u32>,
    /// Only messages whose caption or text contains this (case ignored); turns the paged mode on.
    #[serde(default)]
    #[ts(optional)]
    pub search: Option<String>,
    /// Paged mode: ignore the saved cursor and read from the oldest message.
    #[serde(default)]
    #[ts(optional)]
    pub restart: Option<bool>,
    /// Sit out Telegram's waits and go on without a click (on when not given).
    #[serde(default)]
    #[ts(optional)]
    pub auto_continue: Option<bool>,
}

impl TransferRequest {
    /// Whether a wait Telegram asks for is sat out and the transfer goes on by itself.
    #[must_use]
    pub fn continues(&self) -> bool {
        self.auto_continue.unwrap_or(true)
    }

    /// Whether the source is read by pages (a page size or a search is set).
    #[must_use]
    pub fn paged(&self) -> bool {
        self.page_size.is_some() || self.search.as_deref().is_some_and(|t| !t.trim().is_empty())
    }
}

/// Where the transfer stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    /// Nothing started.
    Idle,
    /// Copying.
    Running,
    /// Stopped on request; resume continues.
    Paused,
    /// Telegram asked to wait; the transfer goes on by itself at `resume_at_ms`.
    Waiting,
    /// Telegram asked to wait and the transfer will not go on by itself: resume it.
    FloodWait,
    /// Every item handled.
    Finished,
    /// Stopped by an error; `message` has the detail.
    Failed,
}

/// Progress of the transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TransferStatus {
    /// State.
    pub state: TransferState,
    /// Items in the plan.
    pub total: u32,
    /// Copied (now or earlier).
    pub done: u32,
    /// Copied by server-side forward in this run.
    pub forwarded: u32,
    /// Copied by download and upload in this run.
    pub reuploaded: u32,
    /// Failed for good.
    pub failed: u32,
    /// Left out of the plan: the same file was already planned from the source.
    pub skipped_repeated: u32,
    /// Left out of the plan: the file expired.
    pub skipped_expired: u32,
    /// Left out of the plan: the destination already has it.
    pub skipped_present: u32,
    /// Items an earlier run had already moved.
    pub already_done: u32,
    /// Bytes of the items handled so far (all runs).
    pub bytes_done: u64,
    /// Bytes of the whole plan.
    pub bytes_total: u64,
    /// The file being fetched or sent right now, when the client can tell.
    pub file: Option<FileProgress>,
    /// Seconds since this run started moving.
    pub elapsed_seconds: u32,
    /// Bytes per second of this run (0 until the first item).
    pub speed_bps: u64,
    /// Estimated seconds left, once the speed is known.
    pub eta_seconds: Option<u32>,
    /// Seconds Telegram asked to wait (states `waiting` and `flood_wait`).
    pub wait_seconds: Option<u32>,
    /// When that wait ends (Unix ms); nothing is asked of Telegram for this transfer before it.
    pub resume_at_ms: Option<i64>,
    /// While the source chat is being read, before anything is sent: messages read so far.
    pub reading: Option<u32>,
    /// The page of the source a page-by-page run is reading right now, from 1; nothing of it is sent before it is read.
    pub reading_page: Option<u32>,
    /// While the destination's newest messages are read for files it already holds: messages read so far.
    pub reading_destination: Option<u32>,
    /// English detail of a failure.
    pub message: Option<String>,
    /// Messages done and planned per content type (empty before anything is planned).
    pub kinds: Vec<KindProgress>,
    /// The page being moved in a page-by-page run, from 1.
    pub chunk: Option<u32>,
    /// About how many pages that run has; `None` when the chat's counters cannot tell.
    pub chunks: Option<u32>,
    /// Waits Telegram asked for in the last hour.
    pub waits_last_hour: u32,
    /// Those waits are repeated or long enough to warn that the account is at risk.
    pub at_risk: bool,
}

/// How far the bytes of the file being moved are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FileProgress {
    /// Sending to the destination; `false` while fetching from the source.
    pub uploading: bool,
    /// Bytes moved so far.
    pub done: u64,
    /// Bytes of the file (0 when unknown).
    pub total: u64,
}

/// How far one content type is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct KindProgress {
    /// Content type.
    pub kind: ContentType,
    /// Messages moved, now or earlier.
    pub done: u32,
    /// Messages planned.
    pub total: u32,
}

/// The folders of the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct AboutInfo {
    /// App version (the workspace version).
    pub version: String,
    /// Short git commit of the build, or "unknown".
    pub commit: String,
    /// UTC build date, `YYYY-MM-DD`.
    pub build_date: String,
    /// `0.1.0 (commit, build date)`: the About line, also used by the error details.
    pub version_line: String,
    /// Config folder.
    pub config: String,
    /// Data folder (sessions, transfer state).
    pub data: String,
    /// Logs folder.
    pub logs: String,
    /// Cache folder.
    pub cache: String,
    /// The demo account is in use (no Telegram).
    pub demo: bool,
    /// This build contains the real Telegram client (cargo feature `mtproto`).
    pub real_client: bool,
}

/// A language argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LangArg {
    /// The language.
    pub lang: Lang,
}

/// A text with markdown (the guide).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct MarkdownPage {
    /// Markdown source.
    pub markdown: String,
}

/// What an activity event is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    /// Opening the session to Telegram (or the demo account).
    Connect,
    /// Login steps and logout.
    Login,
    /// Fetching the chat lists of the pickers.
    Chats,
    /// Reading a chat for the preview or the plan list.
    Preview,
    /// The transfer: start, plan, retries, end.
    Transfer,
    /// One message or album of a transfer.
    Item,
    /// Saving a report.
    Report,
    /// Deleting moved messages from the source chat.
    Delete,
    /// Saving keys or settings.
    Settings,
    /// The app itself (an internal error).
    App,
}

/// Where an operation stands. `start`, `progress` and `retry` keep it open; `ok`, `error` and `cancel` end it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ActivityPhase {
    /// It began.
    Start,
    /// A step of it is done.
    Progress,
    /// It worked.
    Ok,
    /// It failed; `code` and `detail` say why.
    Error,
    /// A call failed and is tried again after a wait (Telegram's `FLOOD_WAIT` or a network failure).
    Retry,
    /// It stopped on request.
    Cancel,
}

/// One thing the app did, for the status bar and the activity panel. Never holds a secret or message text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ActivityEvent {
    /// Increasing number of the event (from 1): ask for the events after it.
    pub seq: u64,
    /// The operation: the start, progress and end of one operation share it.
    pub op: u64,
    /// Unix time in milliseconds.
    pub time_ms: i64,
    /// What it is about.
    pub kind: ActivityKind,
    /// Where it stands.
    pub phase: ActivityPhase,
    /// UI text key of the plain-language line (`assets/i18n`), filled with `args`.
    pub text: String,
    /// The `{0}`, `{1}` values of the text.
    pub args: Vec<String>,
    /// English technical detail (an error message), shown under "details".
    pub detail: Option<String>,
    /// The error code of a failed operation.
    pub code: Option<ErrorCode>,
}

/// The link to Telegram as the status bar shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    /// No session is open yet (or after logout).
    NotConnected,
    /// The session is being opened.
    Connecting,
    /// The session is open.
    Connected,
    /// Telegram asked to wait (`FLOOD_WAIT`); `wait_until_ms` says until when.
    Waiting,
    /// The last attempt to open the session failed; the next call tries again.
    Failed,
}

/// Ask for the events after `since` (0 for all that are kept).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ActivitySince {
    /// The `next` of the last page, or 0.
    pub since: u64,
}

/// New events and the state of the link, polled by the status bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ActivityPage {
    /// Events after `since`, oldest first.
    pub events: Vec<ActivityEvent>,
    /// Pass as `since` next time.
    pub next: u64,
    /// Some events after `since` were dropped (only the last few hundred are kept).
    pub dropped: bool,
    /// The link to Telegram.
    pub connection: ConnectionState,
    /// Until when Telegram asked to wait (Unix ms), while `connection` is `waiting`.
    pub wait_until_ms: Option<i64>,
    /// The last login state seen.
    pub login: LoginState,
    /// What runs now (the newest open operation; a running transfer shows its counts), if anything.
    pub current: Option<ActivityEvent>,
}

/// UI texts of one language: key to text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TextTable {
    /// `key` to text.
    pub entries: std::collections::BTreeMap<String, String>,
}
